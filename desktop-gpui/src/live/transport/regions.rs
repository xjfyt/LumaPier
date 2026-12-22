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

const MAX_TILES: usize = 32;

#[derive(Default, Clone, Copy)]
struct Tile {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    sx: u32,
    sy: u32,
}

impl Tile {
    fn within(self, width: u32, height: u32, source_width: u32, source_height: u32) -> bool {
        self.w > 0
            && self.h > 0
            && self.x + self.w <= width
            && self.y + self.h <= height
            && self.sx + self.w <= source_width
            && self.sy + self.h <= source_height
    }

    // Copy each output byte once, always reading the immutable base. A
    // scroll can overlap its own source in either direction.
    fn scroll(self, base: &[u8], width: u32) -> Vec<u8> {
        let stride = width as usize * 4;
        let row_bytes = self.w as usize * 4;
        let mut frame = Vec::with_capacity(base.len());
        let mut start = 0;
        for row in 0..self.h {
            let dst = (self.y + row) as usize * stride + self.x as usize * 4;
            let src = (self.sy + row) as usize * stride + self.sx as usize * 4;
            frame.extend_from_slice(&base[start..dst]);
            frame.extend_from_slice(&base[src..src + row_bytes]);
            start = dst + row_bytes;
        }
        frame.extend_from_slice(&base[start..]);
        frame
    }
}

// Every patch describes a single JPEG. LPR1 is the special case of one
// tile covering the entire JPEG. LPS1 first reuses a strip of the base.
struct Patch<'a> {
    id: u32,
    width: u32,
    height: u32,
    count: usize,
    scroll: Option<Tile>,
    rects: [Tile; MAX_TILES],
    jpeg: &'a [u8],
}

impl<'a> Patch<'a> {
    fn tiles(&self) -> &[Tile] {
        &self.rects[..self.count]
    }

    fn parse(packet: &'a [u8], atlas: bool) -> Result<Self, &'static str> {
        let (prefix, body) = packet.split_at_checked(8).ok_or(INVALID)?;
        let id = u32::from_be_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]);
        if id == 0 {
            return Err(INVALID);
        }
        let mut rects = [Tile::default(); MAX_TILES];
        let mut scroll = None;
        let (width, height, count, jpeg) = match &prefix[..4] {
            b"LPR1" => {
                let (rect, jpeg) = body.split_at_checked(8).ok_or(INVALID)?;
                let [x, y, w, h] = fields(rect)?;
                rects[0] = Tile {
                    x,
                    y,
                    w,
                    h,
                    sx: 0,
                    sy: 0,
                };
                (w, h, 1, jpeg)
            }
            b"LPA1" | b"LPS1" if atlas => {
                let (body, min_count) = if &prefix[..4] == b"LPS1" {
                    let (rect, rest) = body.split_at_checked(12).ok_or(INVALID)?;
                    let [x, y, w, h, sx, sy] = fields(rect)?;
                    let tile = Tile { x, y, w, h, sx, sy };
                    if x != sx || y == sy || !tile.within(3840, 2160, 3840, 2160) {
                        return Err(INVALID);
                    }
                    scroll = Some(tile);
                    (rest, 1)
                } else {
                    (body, 2)
                };
                let (head, rest) = body.split_at_checked(5).ok_or(INVALID)?;
                let [width, height] = fields(&head[..4])?;
                let count = usize::from(head[4]);
                if !(min_count..=MAX_TILES).contains(&count) {
                    return Err(INVALID);
                }
                let (tiles, jpeg) = rest.split_at_checked(count * 12).ok_or(INVALID)?;
                for (dest, bytes) in rects.iter_mut().zip(tiles.as_chunks::<12>().0) {
                    let [x, y, w, h, sx, sy] = fields(bytes)?;
                    *dest = Tile { x, y, w, h, sx, sy };
                }
                (width, height, count, jpeg)
            }
            _ => return Err(INVALID),
        };
        if width > 3840 || height > 2160 || !jpeg.starts_with(&[0xff, 0xd8]) {
            return Err(INVALID);
        }
        let mut remaining = width * height;
        for t in &rects[..count] {
            if !t.within(3840, 2160, width, height) {
                return Err(INVALID);
            }
            remaining = remaining.checked_sub(t.w * t.h).ok_or(INVALID)?;
        }
        Ok(Self {
            id,
            width,
            height,
            count,
            scroll,
            rects,
            jpeg,
        })
    }
}

fn fields<const N: usize>(data: &[u8]) -> Result<[u32; N], &'static str> {
    let items: &[[u8; 2]; N] = data.as_chunks::<2>().0.try_into().map_err(|_| INVALID)?;
    Ok(items.map(|b| u32::from(u16::from_be_bytes(b))))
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
        atlas: bool,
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
        if !regions {
            return Err(INVALID.into());
        }
        let patch = Patch::parse(packet, atlas)?;
        let Some(base) = self.base.as_ref().filter(|base| base.id == patch.id) else {
            // A late update after a reset or a keyframe dropped in transit.
            return Ok(None);
        };
        let size = base.image.size(0);
        let (width, height) = (size.width.0 as u32, size.height.0 as u32);
        if patch
            .scroll
            .is_some_and(|t| !t.within(width, height, width, height))
            || patch
                .tiles()
                .iter()
                .any(|t| t.x + t.w > width || t.y + t.h > height)
        {
            return Err(INVALID.into());
        }
        // Reject oversized images before allocating, then reject undersized
        // ones. Decode the entire atlas once, even for many disjoint tiles.
        let mut reader = image::ImageReader::with_format(
            std::io::Cursor::new(patch.jpeg),
            image::ImageFormat::Jpeg,
        );
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(patch.width);
        limits.max_image_height = Some(patch.height);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let rgb = reader.decode().map_err(|_| INVALID)?.into_rgb8();
        if rgb.dimensions() != (patch.width, patch.height) {
            return Err(INVALID.into());
        }
        let bytes = base.image.as_bytes(0).ok_or(INVALID)?;
        let mut frame = match patch.scroll {
            Some(tile) => tile.scroll(bytes, width),
            None => bytes.to_vec(),
        };
        let pixels = rgb.as_raw().as_chunks::<3>().0;
        let output = frame.as_chunks_mut::<4>().0;
        for t in patch.tiles() {
            for row in 0..t.h {
                let src = ((t.sy + row) * patch.width + t.sx) as usize;
                let dst = ((t.y + row) * width + t.x) as usize;
                let line = &pixels[src..src + t.w as usize];
                let dest = &mut output[dst..dst + t.w as usize];
                for (pixel, &[r, g, b]) in dest.iter_mut().zip(line) {
                    *pixel = [b, g, r, 255];
                }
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

    fn atlas(rects: &[[u16; 6]]) -> Vec<u8> {
        let mut data = b"LPA1".to_vec();
        data.extend(7_u32.to_be_bytes());
        data.extend(16_u16.to_be_bytes());
        data.extend(16_u16.to_be_bytes());
        data.push(rects.len() as u8);
        for rect in rects {
            for field in rect {
                data.extend(field.to_be_bytes());
            }
        }
        let mut image = image::RgbImage::from_pixel(16, 16, image::Rgb([240, 20, 50]));
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            if y >= 8 && x >= 8 {
                *pixel = image::Rgb([30, 40, 220]);
            }
        }
        Encoder::new(&mut data, 94)
            .encode(image.as_raw(), 16, 16, ColorType::Rgb)
            .unwrap();
        data
    }

    fn scroll(copy: [u16; 6], rects: &[[u16; 6]]) -> Vec<u8> {
        let mut bytes = b"LPS1".to_vec();
        bytes.extend(7_u32.to_be_bytes());
        for field in copy {
            bytes.extend(field.to_be_bytes());
        }
        bytes.extend_from_slice(&atlas(rects)[8..]);
        bytes
    }

    #[test]
    fn scroll_uses_the_numbered_image_even_for_overlaps_then_applies_the_atlas() {
        let mut key = Vec::new();
        let mut encoder = Encoder::new(&mut key, 95);
        encoder
            .add_app_segment(15, dimensions::key_marker((32, 16), 7).unwrap())
            .unwrap();
        let original = image::RgbImage::from_fn(32, 16, |x, y| image::Rgb([(y * 14 + x) as u8; 3]));
        encoder
            .encode(original.as_raw(), 32, 16, ColorType::Rgb)
            .unwrap();
        let mut d = Decoder::default();
        let (base, source, _) = d.decode(&key, true, true).unwrap().unwrap();
        let base = base.as_bytes(0).unwrap();
        for (dst, src) in [(4, 0), (0, 4)] {
            let data = scroll([2, dst, 28, 12, 2, src], &[[8, 6, 8, 8, 0, 0]]);
            let (result, actual, ack) = d.decode(&data, true, true).unwrap().unwrap();
            assert_eq!(actual, source);
            assert!(ack.is_none());
            let pixels = result.as_bytes(0).unwrap();
            let decoded = super::super::decode(&data[37..]).unwrap();
            let patch = decoded.as_bytes(0).unwrap();
            for y in 0..16 {
                for x in 0..32 {
                    let index = (y * 32 + x) * 4;
                    let expected = if (8..16).contains(&x) && (6..14).contains(&y) {
                        &patch[((y - 6) * 16 + x - 8) * 4..]
                    } else if (2..30).contains(&x)
                        && (usize::from(dst)..usize::from(dst) + 12).contains(&y)
                    {
                        &base[((y + usize::from(src) - usize::from(dst)) * 32 + x) * 4..]
                    } else {
                        &base[index..]
                    };
                    assert_eq!(&pixels[index..index + 4], &expected[..4]);
                }
            }
        }
    }

    #[test]
    fn scroll_requires_negotiation_and_vertical_copy_within_both_base_bounds() {
        let mut d = Decoder::default();
        let valid = [0, 0, 32, 15, 0, 1];
        let tiles = [[0, 15, 16, 1, 0, 0], [16, 15, 16, 1, 0, 1]];
        let packet = scroll(valid, &tiles);
        assert!(d.decode(&packet, true, false).is_err());
        assert!(d.decode(&packet, false, true).is_err());
        assert!(d.decode(&packet, true, true).unwrap().is_none());
        d.decode(&jpeg(32, 16, 10, Some(7)), true, true)
            .unwrap()
            .unwrap();
        for copy in [
            [0, 1, 8, 8, 1, 0],
            [0, 0, 8, 8, 0, 0],
            [0, 0, 0, 8, 0, 1],
            [0, 1, 8, 0, 0, 0],
            [25, 1, 8, 8, 25, 0],
            [0, 9, 8, 8, 0, 0],
            [0, 0, 8, 8, 0, 9],
            [0, u16::MAX, 1, 1, 0, 1],
        ] {
            assert!(d.decode(&scroll(copy, &tiles), true, true).is_err());
        }
        assert!(d.decode(&scroll(valid, &[]), true, true).is_err());
        assert!(
            d.decode(&scroll(valid, &[tiles[0]; 33]), true, true)
                .is_err()
        );
        assert!(d.decode(&packet, true, true).unwrap().is_some());
    }

    #[test]
    fn atlas_copies_disjoint_tiles_from_distinct_source_offsets() {
        let packet = atlas(&[[0, 0, 8, 8, 8, 8], [24, 8, 8, 8, 0, 0]]);
        let mut d = Decoder::default();
        assert!(d.decode(&packet, false, true).is_err());
        assert!(d.decode(&packet, true, false).is_err());
        assert!(d.decode(&packet, true, true).unwrap().is_none());
        let (base, source, _) = d
            .decode(&jpeg(32, 16, 10, Some(7)), true, true)
            .unwrap()
            .unwrap();
        let (result, actual, ack) = d.decode(&packet, true, true).unwrap().unwrap();
        assert_eq!(source, actual);
        assert!(ack.is_none());
        let pixels = result.as_bytes(0).unwrap();
        let decoded = super::super::decode(&packet[13 + 24..]).unwrap();
        let patch = decoded.as_bytes(0).unwrap();
        for y in 0..16 {
            for x in 0..32 {
                let index = (y * 32 + x) * 4;
                let expected = if x < 8 && y < 8 {
                    &patch[((y + 8) * 16 + x + 8) * 4..]
                } else if x >= 24 && y >= 8 {
                    &patch[((y - 8) * 16 + x - 24) * 4..]
                } else {
                    &base.as_bytes(0).unwrap()[index..]
                };
                assert_eq!(&pixels[index..index + 4], &expected[..4]);
            }
        }
        let (next, _, _) = d
            .decode(&self::patch(7, [12, 4, 8, 8]), true, true)
            .unwrap()
            .unwrap();
        assert_eq!(next.as_bytes(0).unwrap()[0], base.as_bytes(0).unwrap()[0]);
    }

    #[test]
    fn atlas_enforces_budget_count_and_both_coordinate_spaces() {
        let mut d = Decoder::default();
        d.decode(&jpeg(32, 16, 10, Some(7)), true, true)
            .unwrap()
            .unwrap();
        let tile = [0, 0, 8, 8, 0, 0];
        for other in [
            [25, 0, 8, 8, 0, 0],
            [0, 9, 8, 8, 0, 0],
            [0, 0, 8, 8, 9, 0],
            [0, 0, 8, 8, 0, 9],
            [0, 0, 0, 8, 0, 0],
            [0, 0, 8, 0, 0, 0],
            [0, 0, 16, 16, 0, 0],
            [0, 0, 1, 1, 65535, 0],
        ] {
            assert!(d.decode(&atlas(&[tile, other]), true, true).is_err());
        }
        for n in [0, 1, 33] {
            assert!(
                d.decode(&atlas(&vec![[0, 0, 1, 1, 0, 0]; n]), true, true)
                    .is_err()
            );
        }
        let tiles: Vec<_> = (0..32).map(|n| [n, 0, 1, 1, n % 16, n / 16]).collect();
        let valid = atlas(&tiles);
        assert!(d.decode(&valid, true, true).unwrap().is_some());
        for (i, n) in [(8, 15_u16), (10, 17), (8, 3841), (10, 2161), (10, 0)] {
            let mut bad = valid.clone();
            bad[i..i + 2].copy_from_slice(&n.to_be_bytes());
            assert!(d.decode(&bad, true, true).is_err());
        }
        let mut oversized = valid.clone();
        oversized.resize(1024 * 1024 - 1, 0);
        oversized.extend([0xff, 0xd9]);
        assert!(d.decode(&oversized, true, true).is_err());
        for n in 0..13 + 32 * 12 {
            let mut short = valid[..n].to_vec();
            short.extend([0xff, 0xd9]);
            assert!(d.decode(&short, true, true).is_err());
        }
    }

    #[test]
    fn patches_are_relative_to_the_last_numbered_frame_even_after_plain_jpegs() {
        let mut decoder = Decoder::default();
        let frame = jpeg(32, 16, 10, Some(7));
        let (base, source, ack) = decoder.decode(&frame, true, false).unwrap().unwrap();
        assert_eq!(ack, Some(7));
        assert_eq!(source, Some((1920, 1080)));
        let (first, _, _) = decoder
            .decode(&patch(7, [0, 0, 8, 8]), true, false)
            .unwrap()
            .unwrap();
        assert!(first.as_bytes(0).unwrap()[0] > 230);
        let (_, _, ack) = decoder
            .decode(&jpeg(16, 16, 80, None), true, false)
            .unwrap()
            .unwrap();
        assert!(ack.is_none());
        let (second, actual, ack) = decoder
            .decode(&patch(7, [24, 8, 8, 8]), true, false)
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
        assert!(decoder.decode(&delta, false, false).is_err());
        assert!(decoder.decode(&delta, true, false).unwrap().is_none());
        let key = jpeg(32, 16, 10, Some(7));
        assert!(
            decoder
                .decode(&key, false, false)
                .unwrap()
                .unwrap()
                .2
                .is_none()
        );
        assert!(decoder.decode(&delta, true, false).unwrap().is_none());
        decoder.decode(&key, true, false).unwrap().unwrap();
        decoder
            .decode(&jpeg(32, 16, 20, Some(8)), true, false)
            .unwrap()
            .unwrap();
        assert!(decoder.decode(&delta, true, false).unwrap().is_none());
        assert!(
            decoder
                .decode(&patch(8, [0, 0, 8, 8]), true, false)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_colored_patch_uses_the_same_pixel_layout_as_a_full_image() {
        let mut decoder = Decoder::default();
        decoder
            .decode(&jpeg(32, 16, 10, Some(7)), true, false)
            .unwrap()
            .unwrap();
        let mut data = patch(7, [1, 1, 8, 8]);
        data.truncate(16);
        Encoder::new(&mut data, 90)
            .encode(&[239, 39, 13].repeat(64), 8, 8, ColorType::Rgb)
            .unwrap();
        let plain = super::super::decode(&data[16..]).unwrap();
        let (patched, _, _) = decoder.decode(&data, true, false).unwrap().unwrap();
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
            .decode(&jpeg(32, 16, 10, Some(7)), true, false)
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
            assert!(decoder.decode(&patch(7, rect), true, false).is_err());
        }
        assert!(
            decoder
                .decode(&patch(0, [0, 0, 8, 8]), true, false)
                .is_err()
        );
        let good = patch(7, [24, 8, 8, 8]);
        for n in 0..good.len() {
            assert!(decoder.decode(&good[..n], true, false).is_err());
        }
        assert!(decoder.decode(&good, true, false).unwrap().is_some());
    }
}
