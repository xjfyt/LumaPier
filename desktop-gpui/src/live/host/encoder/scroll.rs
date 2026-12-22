//! Detect vertical scrolling in a large viewport. Sparse probes only propose
//! an offset. The atlas pass checks *every* byte against the resulting view
//! and sends the residual, including sticky headers, cursors and new text.
use super::regions::MCU;
use image::RgbImage;

pub(super) fn find(
    base: &RgbImage,
    current: &RgbImage,
    [left, top, right, bottom]: [usize; 4],
) -> Option<[u16; 6]> {
    let (width, height) = (right - left, bottom - top);
    if width < 320 || height < 256 {
        return None;
    }
    let stride = base.width() as usize * 3;
    let before = base.as_raw();
    let after = current.as_raw();
    // Limit both the search and the amount of new content to a third of
    // the viewport. Ignore uniform samples and ambiguous repeating rows.
    let limit = (height / 3).min(512);
    let mut offsets = [0i32; 12];
    let mut used = 0;
    for i in 0..12 {
        let y = top + height * (i * 5 % 12 + 6) / 24;
        let x = left + (width - 64) * [1, 3, 2, 5, 4, 6][i % 6] / 7;
        let start = y * stride + 3 * x;
        let sample = &after[start..start + 192];
        if sample == &before[start..start + 192] || sample[3..] == sample[..189] {
            continue;
        }
        let mut hits =
            (top.max(y.saturating_sub(limit))..(bottom - 7).min(y + limit + 1)).filter(|row| {
                let p = row * stride + 3 * x;
                // A glyph can repeat identical scanlines. Compare the next
                // seven rows too before declaring an offset ambiguous.
                &before[p..p + 192] == sample
                    && (1..8).all(|j| {
                        let span = j * stride;
                        before[p + span..p + span + 192] == after[start + span..start + span + 192]
                    })
            });
        let Some(row) = hits.next() else { continue };
        if hits.next().is_some() {
            continue;
        }
        let dy = row as i32 - y as i32;
        if offsets[..used].iter().filter(|&&d| d == dy).count() >= 2 {
            // Copy full MCU bands, but keep the exact source offset.
            let exposed = (dy.unsigned_abs() as usize).next_multiple_of(MCU);
            let dst = if dy > 0 { top } else { top + exposed };
            let src = (dst as i32 + dy) as usize;
            return Some([left, dst, width, height - exposed, left, src].map(|v| v as u16));
        }
        offsets[used] = dy;
        used += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::regions::{Update, plan};
    use image::{Rgb, RgbImage, imageops};

    #[test]
    fn sub_block_and_odd_scroll_restore_every_byte_including_surface_edges() {
        let (w, h) = (743, 429);
        let page = RgbImage::from_fn(w, h + 256, |x, y| {
            Rgb([(y % 251) as u8, (y / 251) as u8, (x % 133) as u8])
        });
        let base = imageops::crop_imm(&page, 0, 128, w, h).to_image();
        for dy in [1, -1, 7, -11, 16, -23, 57, -103] {
            let mut next = imageops::crop_imm(&page, 0, (128 + dy) as u32, w, h).to_image();
            // A tiny edit between the probed rows must also survive.
            next.put_pixel(w - 1, 99, Rgb([0; 3]));
            let Some(Update::Scroll([x, y, width, height, sx, sy], tiles, jpeg)) =
                plan(&base, &next, true)
            else {
                panic!("expected scroll {dy}")
            };
            let mut restored = base.clone();
            let moved =
                imageops::crop_imm(&base, sx.into(), sy.into(), width.into(), height.into());
            imageops::replace(&mut restored, &*moved, x.into(), y.into());
            for [x, y, w, h, sx, sy] in tiles {
                let patch = imageops::crop_imm(&jpeg, sx.into(), sy.into(), w.into(), h.into());
                imageops::replace(&mut restored, &*patch, x.into(), y.into());
            }
            assert!(restored == next, "scroll {dy}");
        }
    }
}
