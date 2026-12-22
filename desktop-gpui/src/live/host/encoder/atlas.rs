//! Pack distant changes into one JPEG while keeping its 4:2:0 MCU grid.
//! All comparisons are against the confirmed full frame, never a prior patch.
use super::regions::{MCU, Update};
use image::RgbImage;

const MAX_RECTS: usize = 32;
const MAX_WIDTH: usize = 3840;
const MAX_HEIGHT: usize = 2160;

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

pub(super) fn pack(base: &RgbImage, current: &RgbImage, bounds: [usize; 4]) -> Option<Update> {
    pack_against(base, current, bounds, None).or_else(|| {
        let copy = super::scroll::find(base, current, bounds)?;
        pack_against(base, current, bounds, Some(copy))
    })
}

fn pack_against(
    base: &RgbImage,
    current: &RgbImage,
    [left, top, right, bottom]: [usize; 4],
    copy: Option<[u16; 6]>,
) -> Option<Update> {
    let before = base.as_raw();
    let after = current.as_raw();
    let stride = current.width() as usize * 3;
    let columns = (right - left).div_ceil(MCU);
    let area = (right - left) * (bottom - top);
    let mut rects: Vec<Rect> = Vec::with_capacity(MAX_RECTS);
    let mut pixels = 0;
    for y in (top..bottom).step_by(MCU) {
        let h = MCU.min(bottom - y);
        let mut dirty = [false; MAX_WIDTH / MCU];
        // Compare against a virtual copy of the shifted strip without
        // allocating a second desktop. The copy spans exactly [left,right).
        let reference_y = if let Some([_, dst, _, rows, _, src]) = copy {
            if y < dst as usize || y + h > usize::from(dst + rows) {
                dirty[..columns].fill(true);
                None
            } else {
                Some(y - dst as usize + src as usize)
            }
        } else {
            Some(y)
        };
        if let Some(reference_y) = reference_y {
            for row in y..y + h {
                let range = row * stride + left * 3..row * stride + right * 3;
                let start = (reference_y + row - y) * stride + left * 3;
                let (a, b) = (&before[start..start + range.len()], &after[range]);
                // One memcmp for clean rows. Even a one-pixel change must count.
                if a == b {
                    continue;
                }
                for (changed, (p, q)) in dirty
                    .iter_mut()
                    .zip(a.chunks(MCU * 3).zip(b.chunks(MCU * 3)))
                {
                    *changed = *changed || p != q;
                }
                if dirty[..columns].iter().all(|v| *v) {
                    break;
                }
            }
        }
        // Join horizontal runs (including one clean tile between text
        // glyphs), extending matching runs from the preceding band.
        let mut i = 0;
        while i < columns {
            if !dirty[i] {
                i += 1;
                continue;
            }
            let start = i;
            i += 1;
            while i < columns && (dirty[i] || (i + 1 < columns && dirty[i + 1])) {
                i += 1;
            }
            let x = left + start * MCU;
            let w = right.min(left + i * MCU) - x;
            pixels += w * h;
            // Don't pay for an atlas unless it at least halves the area.
            if pixels * 2 > area {
                return None;
            }
            if let Some(prev) = rects
                .iter_mut()
                .rev()
                .find(|r| r.x == x && r.w == w && r.y + r.h == y)
            {
                prev.h += h;
            } else if rects.len() == MAX_RECTS {
                return None;
            } else {
                rects.push(Rect { x, y, w, h });
            }
        }
    }
    if rects.is_empty() || (copy.is_none() && rects.len() < 2) {
        return None;
    }
    rects.sort_unstable_by_key(|r| std::cmp::Reverse(r.h));
    // At most 240 widths x 32 placements. Reject wasted space after padding
    // and charge at least one MCU's worth of pixels per rectangle.
    let minimum = rects.iter().map(|r| r.w).max()?.next_multiple_of(MCU);
    let maximum = rects
        .iter()
        .map(|r| r.w.next_multiple_of(MCU))
        .sum::<usize>()
        .min(MAX_WIDTH);
    let mut best = None;
    for width in (minimum..=maximum).step_by(MCU) {
        let height = layout(&rects, width, |_, _, _| {});
        let cost = width * height + rects.len() * MCU * MCU;
        if height <= MAX_HEIGHT && cost * 2 <= area && best.is_none_or(|(c, _, _)| cost < c) {
            best = Some((cost, width, height));
        }
    }
    let (_, width, height) = best?;
    let mut atlas = RgbImage::new(width as u32, height as u32);
    let output = atlas.as_flat_samples_mut().samples;
    let mut entries = Vec::with_capacity(rects.len());
    layout(&rects, width, |r, ax, ay| {
        entries.push([r.x, r.y, r.w, r.h, ax, ay].map(|n| n as u16));
        // At odd display edges replicate the final pixel/row into the MCU
        // padding, avoiding black seams from chroma subsampling.
        for dy in 0..r.h.next_multiple_of(MCU) {
            let start = (r.y + dy.min(r.h - 1)) * stride + r.x * 3;
            let row = &after[start..start + r.w * 3];
            let dest = ((ay + dy) * width + ax) * 3;
            output[dest..dest + row.len()].copy_from_slice(row);
            for tail in output[dest + row.len()..dest + r.w.next_multiple_of(MCU) * 3]
                .as_chunks_mut::<3>()
                .0
            {
                tail.copy_from_slice(&row[row.len() - 3..]);
            }
        }
    });
    Some(match copy {
        Some(area) => Update::Scroll(area, entries, atlas),
        None => Update::Atlas(entries, atlas),
    })
}

fn layout(rects: &[Rect], width: usize, mut place: impl FnMut(Rect, usize, usize)) -> usize {
    let (mut x, mut y, mut next) = (0, 0, 0);
    for &r in rects {
        if x + r.w > width {
            x = 0;
            y = next;
        }
        place(r, x, y);
        x += r.w.next_multiple_of(MCU);
        next = next.max(y + r.h.next_multiple_of(MCU));
    }
    next
}

#[cfg(test)]
mod tests {
    use super::super::regions::plan;
    use super::*;
    use image::{Rgb, imageops};

    #[test]
    fn distant_cursor_and_edit_reconstruct_from_one_atlas_including_odd_edges() {
        let mut base = RgbImage::from_pixel(1366, 765, Rgb([236; 3]));
        let mut frame = base.clone();
        let cursor = RgbImage::new(17, 19);
        imageops::replace(&mut base, &cursor, 6, 18);
        imageops::replace(&mut frame, &cursor, 1349, 746);
        imageops::replace(&mut frame, &RgbImage::new(214, 24), 494, 355);
        assert!(plan(&base, &frame, false).is_none());
        let Some(Update::Atlas(entries, atlas)) = plan(&base, &frame, true) else {
            panic!("expected a packed update");
        };
        assert_eq!(entries.len(), 3);
        assert_eq!((atlas.width() % 16, atlas.height() % 16), (0, 0));
        let mut restored = base.clone();
        for [x, y, w, h, sx, sy] in entries {
            assert_eq!((x | y | sx | sy) % 16, 0);
            let region = imageops::crop_imm(&atlas, sx.into(), sy.into(), w.into(), h.into());
            imageops::replace(&mut restored, &*region, x.into(), y.into());
            if x as u32 + w as u32 == frame.width() {
                // The lower-right MCU contains replicated edge pixels.
                assert_eq!(
                    atlas.get_pixel(
                        (sx + w.next_multiple_of(16) - 1).into(),
                        (sy + h.next_multiple_of(16) - 1).into()
                    ),
                    frame.get_pixel(1365, 764)
                );
            }
        }
        assert!(restored == frame);
    }

    #[test]
    fn nearby_changes_dense_motion_and_fragmentation_keep_existing_fallbacks() {
        let base = RgbImage::new(1280, 720);
        let mut sparse = base.clone();
        let white = Rgb([255; 3]);
        sparse.put_pixel(1, 8, white);
        sparse.put_pixel(39, 42, white);
        assert!(matches!(
            plan(&base, &sparse, true),
            Some(Update::Single(..))
        ));
        // More than 32 isolated runs must not produce a partial atlas.
        for i in 0..33 {
            sparse.put_pixel((i % 11) * 64, (i / 11) * 96, white);
        }
        let Some(Update::Single(x, y, crop)) = plan(&base, &sparse, true) else {
            panic!()
        };
        let mut rebuilt = base.clone();
        imageops::replace(&mut rebuilt, &crop, x.into(), y.into());
        assert!(rebuilt == sparse);
        assert!(plan(&base, &RgbImage::from_pixel(1280, 720, white), true).is_none());
    }
}
