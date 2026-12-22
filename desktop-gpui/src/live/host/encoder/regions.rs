//! Each region replaces part of the last acknowledged full frame. It never
//! depends on the previous region, so queued regions may safely be dropped.
use image::RgbImage;

// The encoder uses JPEG 4:2:0. Preserve the block grid at both crop edges.
pub(super) const MCU: usize = 16;
const BLOCK: usize = MCU * 3;

fn differs((a, b): (&[u8], &[u8])) -> bool {
    a != b
}

pub(super) enum Update {
    Single(u16, u16, RgbImage),
    // Destination x/y, actual width/height, and source x/y in the atlas.
    Atlas(Vec<[u16; 6]>, RgbImage),
    Scroll([u16; 6], Vec<[u16; 6]>, RgbImage),
}

pub(super) fn plan(base: &RgbImage, current: &RgbImage, atlas: bool) -> Option<Update> {
    let (w, h) = current.dimensions();
    if base.dimensions() != (w, h) || !(1..=3840).contains(&w) || !(1..=2160).contains(&h) {
        return None;
    }
    let stride = w as usize * 3;
    let height = h as usize;
    let len = height * stride;
    let before = &base.as_raw()[..len];
    let after = &current.as_raw()[..len];
    let mut rows = before.chunks_exact(stride).zip(after.chunks_exact(stride));
    // Slice equality lets the platform compare long runs of unchanged bytes.
    let Some(first) = rows.clone().position(differs) else {
        // The last displayed region may still be visible. Send a real MCU to
        // make the receiver restore its base, even if the cursor just vanished.
        return extract(after, stride, 0, 0, stride.min(BLOCK), height.min(MCU));
    };
    let last = rows.rposition(differs)?;
    let top = first / MCU * MCU;
    let bottom = (last + 1).next_multiple_of(MCU).min(height);
    let mut left = stride;
    let mut right = 0;
    // Check the two extremes first. A long cursor jump can then skip a
    // redundant scan of all the unchanged rows between the two positions.
    for y in [first, last].into_iter().chain(first + 1..last) {
        let start = y * stride;
        let a = &before[start..start + stride];
        let b = &after[start..start + stride];
        // Only pixels outside the accumulated rectangle can extend it.
        if a[..left] != b[..left] {
            left = a[..left]
                .chunks(BLOCK)
                .zip(b[..left].chunks(BLOCK))
                .position(differs)?
                * BLOCK;
        }
        if a[right..] != b[right..] {
            let end = a[right..]
                .chunks(BLOCK)
                .zip(b[right..].chunks(BLOCK))
                .rposition(differs)?;
            right = (right + (end + 1) * BLOCK).min(stride);
        }
        if left == 0 && right == stride {
            break;
        }
    }
    let bytes = (right - left) * (bottom - top);
    if atlas
        && bytes >= 128 * 128 * 3
        && let Some(update) = super::atlas::pack(base, current, [left / 3, top, right / 3, bottom])
    {
        return Some(update);
    }
    if bytes * 3 >= len * 2 {
        return None;
    }
    extract(after, stride, left, top, right, bottom)
}

fn extract(
    bytes: &[u8],
    stride: usize,
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
) -> Option<Update> {
    let width = right - left;
    let height = bottom - top;
    let mut pixels = Vec::with_capacity(width * height);
    for row in bytes[top * stride..bottom * stride].chunks_exact(stride) {
        pixels.extend_from_slice(&row[left..right]);
    }
    let region = RgbImage::from_raw((width / 3) as u32, height as u32, pixels)?;
    Some(Update::Single((left / 3) as u16, top as u16, region))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, imageops};

    fn crop(base: &RgbImage, current: &RgbImage) -> Option<(u16, u16, RgbImage)> {
        match plan(base, current, false)? {
            Update::Single(x, y, patch) => Some((x, y, patch)),
            Update::Atlas(..) | Update::Scroll(..) => {
                panic!("multi-region output without negotiation")
            }
        }
    }

    fn reconstruct(base: &RgbImage, current: &RgbImage) -> (u16, u16, u32, u32) {
        let (x, y, patch) = crop(base, current).unwrap();
        let mut restored = base.clone();
        imageops::replace(&mut restored, &patch, x.into(), y.into());
        assert!(restored == *current);
        (x, y, patch.width(), patch.height())
    }

    #[test]
    fn office_edit_and_cursor_regions_can_each_replace_the_base() {
        let mut base = RgbImage::from_pixel(1920, 1080, Rgb([240, 240, 240]));
        let document = RgbImage::from_pixel(960, 800, Rgb([255; 3]));
        imageops::replace(&mut base, &document, 300, 80);
        let mut edit = base.clone();
        imageops::replace(&mut edit, &RgbImage::new(200, 20), 360, 110);
        assert_eq!(reconstruct(&base, &edit), (352, 96, 208, 48));

        // A cursor move must cover both the old and the new cursor.
        let mut moved = base.clone();
        let cursor = RgbImage::new(14, 19);
        imageops::replace(&mut base, &cursor, 619, 485);
        imageops::replace(&mut moved, &cursor, 656, 517);
        assert_eq!(reconstruct(&base, &moved), (608, 480, 64, 64));
        assert_eq!(reconstruct(&base, &base), (0, 0, 16, 16));
    }

    #[test]
    fn right_and_bottom_edges_are_clipped_and_every_rgb_byte_counts() {
        let base = RgbImage::new(1366, 765);
        for pixel in [Rgb([1, 0, 0]), Rgb([0, 1, 0]), Rgb([0, 0, 1])] {
            let mut next = base.clone();
            next.put_pixel(1365, 764, pixel);
            assert_eq!(reconstruct(&base, &next), (1360, 752, 6, 13));
            next.put_pixel(1200, 760, pixel);
            assert_eq!(reconstruct(&base, &next), (1200, 752, 166, 13));
        }
        let tiny = RgbImage::new(3, 7);
        assert_eq!(reconstruct(&tiny, &tiny), (0, 0, 3, 7));
    }

    #[test]
    fn large_scroll_or_size_change_prefers_a_full_frame() {
        let base = RgbImage::new(1280, 720);
        let mut scrolled = base.clone();
        let page = RgbImage::from_pixel(1200, 640, Rgb([250; 3]));
        imageops::replace(&mut scrolled, &page, 40, 50);
        assert!(crop(&base, &scrolled).is_none());
        assert!(crop(&base, &RgbImage::new(720, 1280)).is_none());
        let empty = RgbImage::new(0, 0);
        assert!(crop(&empty, &empty).is_none());
    }
}
