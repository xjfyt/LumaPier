//! Read top-down BGR24 scanlines without comparing their DIB padding.
//! Reuse an exclusively owned RGB allocation, writing only changed rows.
//! Queued frames and reference snapshots always retain their own pixels.
use image::RgbImage;
use std::sync::Arc;

pub(super) fn convert<'a>(
    size: (u32, u32),
    rows: impl Iterator<Item = &'a [u8]>,
    previous: Option<&mut Arc<RgbImage>>,
) -> Option<RgbImage> {
    #[cfg(target_arch = "x86_64")]
    let simd = std::is_x86_feature_detected!("ssse3");
    #[cfg(not(target_arch = "x86_64"))]
    let simd = false;
    let Some(previous) = previous.filter(|image| image.dimensions() == size) else {
        return convert_rows(size, rows, None, simd);
    };
    // This also excludes weak references held for idle/ACK comparisons.
    // On a change, move the allocation to the next frame; the caller
    // replaces the emptied slot before the next capture.
    if let Some(image) = Arc::get_mut(previous) {
        let mut changed = false;
        let stride = size.0 as usize * 3;
        for (rgb, bgr) in image
            .as_flat_samples_mut()
            .samples
            .chunks_exact_mut(stride)
            .zip(rows)
        {
            if !equal(bgr, rgb, simd) {
                replace(rgb, bgr, simd);
                changed = true;
            }
        }
        return changed.then(|| std::mem::take(image));
    }
    convert_rows(size, rows, Some(previous), simd)
}

fn convert_rows<'a>(
    size: (u32, u32),
    rows: impl Iterator<Item = &'a [u8]>,
    previous: Option<&RgbImage>,
    simd: bool,
) -> Option<RgbImage> {
    let row = size.0 as usize * 3;
    let len = size.1 as usize * row;
    let old = previous
        .filter(|image| image.dimensions() == size)
        .map(|image| image.as_raw());
    let mut out = Vec::new();
    for (i, raw) in rows.enumerate() {
        debug_assert_eq!(raw.len(), row);
        let start = i * row;
        if let Some(image) = old
            && equal(raw, &image[start..start + row], simd)
        {
            continue;
        }
        if out.is_empty() {
            out.reserve_exact(len);
        }
        if let Some(image) = old {
            out.extend_from_slice(&image[out.len()..start]);
        }
        append(&mut out, raw, simd);
    }
    if out.is_empty() {
        return None;
    }
    if let Some(image) = old {
        out.extend_from_slice(&image[out.len()..len]);
    }
    RgbImage::from_raw(size.0, size.1, out)
}

fn equal(bgr: &[u8], rgb: &[u8], _simd: bool) -> bool {
    #[cfg(target_arch = "x86_64")]
    if _simd {
        // SAFETY: convert detects the feature once, outside the row loop.
        return unsafe { ssse3::equal(bgr, rgb) };
    }
    bgr.as_chunks::<3>()
        .0
        .iter()
        .zip(rgb.as_chunks::<3>().0)
        .all(|(&[b, g, r], &dst)| [r, g, b] == dst)
}

fn append(dst: &mut Vec<u8>, src: &[u8], _simd: bool) {
    #[cfg(target_arch = "x86_64")]
    if _simd {
        // SAFETY: convert detects the feature once, outside the row loop.
        return unsafe { ssse3::append(dst, src) };
    }
    for &[b, g, r] in src.as_chunks::<3>().0 {
        dst.extend_from_slice(&[r, g, b]);
    }
}

fn replace(dst: &mut [u8], src: &[u8], _simd: bool) {
    assert_eq!(dst.len(), src.len());
    #[cfg(target_arch = "x86_64")]
    let offset = if _simd {
        // SAFETY: SSSE3 was detected in convert. dst holds a full writable
        // scanline disjoint from the captured bytes.
        unsafe { ssse3::swizzle(dst.as_mut_ptr(), src) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let offset = 0;
    for (out, &[b, g, r]) in dst[offset..]
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(src[offset..].as_chunks::<3>().0)
    {
        *out = [r, g, b];
    }
}

#[cfg(target_arch = "x86_64")]
mod ssse3 {
    use std::arch::x86_64::*;

    #[target_feature(enable = "ssse3")]
    fn mask() -> __m128i {
        // Five complete BGR pixels per register. Ignore the final byte on
        // comparison; the next store or the scalar tail will overwrite it.
        _mm_setr_epi8(2, 1, 0, 5, 4, 3, 8, 7, 6, 11, 10, 9, 14, 13, 12, 15)
    }

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn equal(bgr: &[u8], rgb: &[u8]) -> bool {
        assert_eq!(bgr.len(), rgb.len());
        let shuf = mask();
        let mut i = 0;
        while i + 16 <= bgr.len() {
            // SAFETY: Both slices have at least 16 bytes remaining, even for
            // a DIB scanline ending at a page boundary. No padding is read.
            let eq = unsafe {
                let a = _mm_loadu_si128(bgr.as_ptr().add(i).cast());
                let b = _mm_loadu_si128(rgb.as_ptr().add(i).cast());
                _mm_cmpeq_epi8(_mm_shuffle_epi8(a, shuf), b)
            };
            if _mm_movemask_epi8(eq) & 0x7fff != 0x7fff {
                return false;
            }
            i += 15;
        }
        super::equal(&bgr[i..], &rgb[i..], false)
    }

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn swizzle(dst: *mut u8, src: &[u8]) -> usize {
        let shuf = mask();
        let mut i = 0;
        while i + 16 <= src.len() {
            // SAFETY: Callers provide a disjoint destination with at least
            // src.len() writable bytes. Each load/store stays within it.
            unsafe {
                let a = _mm_loadu_si128(src.as_ptr().add(i).cast());
                _mm_storeu_si128(dst.add(i).cast(), _mm_shuffle_epi8(a, shuf));
            }
            i += 15;
        }
        i
    }

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn append(dst: &mut Vec<u8>, src: &[u8]) {
        let start = dst.len();
        dst.reserve(src.len());
        // SAFETY: reserved at least src.len() bytes past the end of dst.
        let i = unsafe { swizzle(dst.as_mut_ptr().add(start), src) };
        // SAFETY: All i additional bytes were initialized above. Ignore the
        // extra byte in the final store until its RGB pixel is fully written.
        unsafe {
            dst.set_len(start + i);
        }
        super::append(dst, &src[i..], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_rows_match_scalar_rgb_for_every_tail_and_single_pixel_change() {
        for width in 1..=41 {
            let row = width as usize * 3;
            let stride = row.next_multiple_of(4);
            let size = (width, 5);
            let mut bytes = (0..stride * 5)
                .map(|i| (i * 89 + 17) as u8)
                .collect::<Vec<_>>();
            let read = |src: &[u8], prev: Option<&mut Arc<RgbImage>>| {
                convert(
                    size,
                    src.chunks_exact(stride).map(|line| &line[..row]),
                    prev,
                )
            };
            let mut original = Arc::new(read(&bytes, None).unwrap());
            let scalar = convert_rows(
                size,
                bytes.chunks_exact(stride).map(|line| &line[..row]),
                None,
                false,
            );
            assert_eq!(Some(original.as_ref()), scalar.as_ref());
            assert_eq!(original.get_pixel(0, 0).0, [bytes[2], bytes[1], bytes[0]]);
            if stride > row {
                bytes[row] ^= 1;
            }
            assert!(read(&bytes, Some(&mut original)).is_none());
            // Include every possible ignored byte of overlapping SIMD loads.
            for i in 0..row {
                let j = stride * (i % 5) + i;
                bytes[j] ^= 1;
                let reference = original.clone();
                let changed = read(&bytes, Some(&mut original)).unwrap();
                assert_eq!(Some(changed), read(&bytes, None));
                drop(reference);
                let storage = original.as_raw().as_ptr();
                let changed = read(&bytes, Some(&mut original)).unwrap();
                assert_eq!(storage, changed.as_raw().as_ptr());
                assert_eq!(Some(changed), read(&bytes, None));
                bytes[j] ^= 1;
                original = Arc::new(read(&bytes, None).unwrap());
            }
            assert_eq!(read(&bytes, None).as_ref(), Some(original.as_ref()));
        }
    }

    #[test]
    fn weak_idle_snapshot_and_size_changes_keep_their_original_pixels() {
        let mut original = Arc::new(RgbImage::new(8, 2));
        let snapshot = Arc::downgrade(&original);
        let pixels = [1, 2, 3].repeat(16);
        let next = convert(
            (8, 2),
            pixels.as_chunks::<24>().0.iter().map(|p| p.as_slice()),
            Some(&mut original),
        )
        .unwrap();
        assert_eq!(next.get_pixel(0, 1).0, [3, 2, 1]);
        assert_eq!(snapshot.upgrade().unwrap().get_pixel(0, 1).0, [0; 3]);
        drop(snapshot);
        let resized = convert(
            (4, 4),
            pixels.as_chunks::<12>().0.iter().map(|p| p.as_slice()),
            Some(&mut original),
        )
        .unwrap();
        assert_eq!(resized.dimensions(), (4, 4));
        assert_eq!(original.dimensions(), (8, 2));
    }
}
