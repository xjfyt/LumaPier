//! Every patch is independent of all other patches. Keep one immutable
//! numbered image per session, shared with the UI until its first repaint.
use super::{INVALID, RenderImage};
use crate::live::dimensions;
use std::sync::Arc;

type Decoded = (Arc<RenderImage>, Option<(u32, u32)>, Option<u32>);

struct Base {
    id: u32,
    image: Arc<RenderImage>,
    source: Option<(u32, u32)>,
}

#[derive(Default)]
pub(in crate::live) struct Decoder {
    base: Option<Base>,
}

impl Decoder {
    pub(in crate::live) fn decode(
        &mut self,
        packet: &[u8],
        regions: bool,
    ) -> Result<Option<Decoded>, String> {
        if !regions {
            self.base = None;
        }
        if packet.len() > 1024 * 1024 || !packet.ends_with(&[0xff, 0xd9]) {
            return Err(INVALID.into());
        }
        if packet.starts_with(&[0xff, 0xd8]) {
            let image = super::decode(packet)?;
            let source = dimensions::read(packet);
            let ack = if regions {
                dimensions::base(packet)
            } else {
                None
            };
            // The sender can continue emitting independent JPEGs while it
            // waits for our ACK. These must not evict the numbered image.
            if let Some(id) = ack {
                self.base = Some(Base {
                    id,
                    image: image.clone(),
                    source,
                });
            }
            return Ok(Some((image, source, ack)));
        }
        if !regions || !packet.starts_with(b"LPR1") {
            return Err(INVALID.into());
        }
        let (header, jpeg) = packet.split_at_checked(16).ok_or(INVALID)?;
        let id = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
        let field = |i: usize| u32::from(u16::from_be_bytes([header[i], header[i + 1]]));
        let (x, y, w, h) = (field(8), field(10), field(12), field(14));
        if id == 0
            || w == 0
            || h == 0
            || x + w > 3840
            || y + h > 2160
            || !jpeg.starts_with(&[0xff, 0xd8])
        {
            return Err(INVALID.into());
        }
        let Some(base) = self.base.as_ref().filter(|base| base.id == id) else {
            // A late update after a reset or a keyframe dropped in transit.
            return Ok(None);
        };
        let size = base.image.size(0);
        let (width, height) = (size.width.0 as u32, size.height.0 as u32);
        if x + w > width || y + h > height {
            return Err(INVALID.into());
        }
        // Cap the allocation at the rectangle, then reject undersized JPEGs.
        // Decode once and convert RGB straight into the destination's BGRA.
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(w);
        limits.max_image_height = Some(h);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let patch = reader.decode().map_err(|_| INVALID)?.into_rgb8();
        if patch.dimensions() != (w, h) {
            return Err(INVALID.into());
        }
        let stride = width as usize * 4;
        let row_bytes = w as usize * 4;
        let mut frame = base.image.as_bytes(0).ok_or(INVALID)?.to_vec();
        for (row, pixels) in patch.rows().enumerate() {
            let start = (y as usize + row) * stride + x as usize * 4;
            let dest = &mut frame[start..start + row_bytes];
            for (dst, src) in dest.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                let [r, g, b] = src.0;
                *dst = [b, g, r, 255];
            }
        }
        let full = image::RgbaImage::from_raw(width, height, frame).ok_or(INVALID)?;
        let image = RenderImage::new(vec![image::Frame::new(full)]);
        Ok(Some((Arc::new(image), base.source, None)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ColorType, Encoder};

    fn jpeg(w: u16, h: u16, gray: u8, key: Option<u32>) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 90);
        if let Some(id) = key {
            encoder
                .add_app_segment(15, dimensions::key_marker((1920, 1080), id).unwrap())
                .unwrap();
        }
        encoder
            .encode(
                &vec![gray; usize::from(w) * usize::from(h) * 3],
                w,
                h,
                ColorType::Rgb,
            )
            .unwrap();
        bytes
    }

    fn patch(id: u32, rect: [u16; 4]) -> Vec<u8> {
        let mut bytes = b"LPR1".to_vec();
        bytes.extend_from_slice(&id.to_be_bytes());
        for value in rect {
            bytes.extend_from_slice(&value.to_be_bytes());
        }
        bytes.extend_from_slice(&jpeg(8, 8, 245, None));
        bytes
    }

    #[test]
    fn patches_are_relative_to_the_last_numbered_frame_even_after_plain_jpegs() {
        let mut decoder = Decoder::default();
        let frame = jpeg(32, 16, 10, Some(7));
        let (base, source, ack) = decoder.decode(&frame, true).unwrap().unwrap();
        assert_eq!(ack, Some(7));
        assert_eq!(source, Some((1920, 1080)));
        let (first, _, _) = decoder
            .decode(&patch(7, [0, 0, 8, 8]), true)
            .unwrap()
            .unwrap();
        assert!(first.as_bytes(0).unwrap()[0] > 230);
        let (_, _, ack) = decoder
            .decode(&jpeg(16, 16, 80, None), true)
            .unwrap()
            .unwrap();
        assert!(ack.is_none());
        let (second, actual, ack) = decoder
            .decode(&patch(7, [24, 8, 8, 8]), true)
            .unwrap()
            .unwrap();
        assert_eq!(actual, source);
        assert!(ack.is_none());
        let bytes = second.as_bytes(0).unwrap();
        assert_eq!(bytes.len(), 32 * 16 * 4);
        assert_eq!(bytes[0], base.as_bytes(0).unwrap()[0]);
        assert!(bytes[0] < 20);
        assert!(bytes[bytes.len() - 4] > 230);
    }

    #[test]
    fn only_negotiated_matching_keys_allow_patches() {
        let mut decoder = Decoder::default();
        let delta = patch(7, [0, 0, 8, 8]);
        assert!(decoder.decode(&delta, false).is_err());
        assert!(decoder.decode(&delta, true).unwrap().is_none());
        let key = jpeg(32, 16, 10, Some(7));
        assert!(decoder.decode(&key, false).unwrap().unwrap().2.is_none());
        assert!(decoder.decode(&delta, true).unwrap().is_none());
        decoder.decode(&key, true).unwrap().unwrap();
        decoder
            .decode(&jpeg(32, 16, 20, Some(8)), true)
            .unwrap()
            .unwrap();
        assert!(decoder.decode(&delta, true).unwrap().is_none());
        assert!(
            decoder
                .decode(&patch(8, [0, 0, 8, 8]), true)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_colored_patch_uses_the_same_pixel_layout_as_a_full_image() {
        let mut decoder = Decoder::default();
        decoder
            .decode(&jpeg(32, 16, 10, Some(7)), true)
            .unwrap()
            .unwrap();
        let mut data = patch(7, [1, 1, 8, 8]);
        data.truncate(16);
        Encoder::new(&mut data, 90)
            .encode(&[239, 39, 13].repeat(64), 8, 8, ColorType::Rgb)
            .unwrap();
        let plain = super::super::decode(&data[16..]).unwrap();
        let (patched, _, _) = decoder.decode(&data, true).unwrap().unwrap();
        let pixels = patched.as_bytes(0).unwrap();
        for row in 0..8 {
            let off = ((row + 1) * 32 + 1) * 4;
            assert_eq!(
                &pixels[off..off + 32],
                &plain.as_bytes(0).unwrap()[row * 32..(row + 1) * 32]
            );
        }
    }

    #[test]
    fn malformed_regions_never_replace_the_confirmed_image() {
        let mut decoder = Decoder::default();
        decoder
            .decode(&jpeg(32, 16, 10, Some(7)), true)
            .unwrap()
            .unwrap();
        for rect in [
            [0, 0, 0, 8],
            [0, 0, 8, 0],
            [25, 8, 8, 8],
            [24, 9, 8, 8],
            [u16::MAX, 0, 8, 8],
            [0, u16::MAX, 8, 8],
            [0, 0, 4, 16],
            [0, 0, 8, 7],
        ] {
            assert!(decoder.decode(&patch(7, rect), true).is_err());
        }
        assert!(decoder.decode(&patch(0, [0, 0, 8, 8]), true).is_err());
        let good = patch(7, [24, 8, 8, 8]);
        for n in 0..good.len() {
            assert!(decoder.decode(&good[..n], true).is_err());
        }
        assert!(decoder.decode(&good, true).unwrap().is_some());
    }
}
