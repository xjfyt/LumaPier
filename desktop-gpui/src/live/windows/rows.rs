//! Convert top-down BGRX scanlines to RGB, ignoring the reserved byte.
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
        for (rgb, bgrx) in image
            .as_flat_samples_mut()
            .samples
            .chunks_exact_mut(stride)
            .zip(rows)
        {
            if !equal(bgrx, rgb, simd) {
                replace(rgb, bgrx, simd);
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
        debug_assert_eq!(raw.len(), size.0 as usize * 4);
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

fn equal(bgrx: &[u8], rgb: &[u8], _simd: bool) -> bool {
    assert_eq!(bgrx.len() / 4 * 3, rgb.len());
    #[cfg(target_arch = "x86_64")]
    if _simd {
        // SAFETY: convert detects the feature once, outside the row loop.
        return unsafe { ssse3::equal(bgrx, rgb) };
    }
    bgrx.as_chunks::<4>()
        .0
        .iter()
        .zip(rgb.as_chunks::<3>().0)
        .all(|(&[b, g, r, _], &dst)| [r, g, b] == dst)
}

fn append(dst: &mut Vec<u8>, src: &[u8], _simd: bool) {
    #[cfg(target_arch = "x86_64")]
    if _simd {
        // SAFETY: convert detects the feature once, outside the row loop.
        return unsafe { ssse3::append(dst, src) };
    }
    for &[b, g, r, _] in src.as_chunks::<4>().0 {
        dst.extend_from_slice(&[r, g, b]);
    }
}

fn replace(dst: &mut [u8], src: &[u8], _simd: bool) {
    assert_eq!(dst.len(), src.len() / 4 * 3);
    #[cfg(target_arch = "x86_64")]
    let pixels = if _simd {
        // SAFETY: SSSE3 was detected in convert. dst holds a full writable
        // scanline disjoint from the captured bytes.
        unsafe { ssse3::swizzle(dst.as_mut_ptr(), src) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let pixels = 0;
    for (out, &[b, g, r, _]) in dst[pixels * 3..]
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(src[pixels * 4..].as_chunks::<4>().0)
    {
        *out = [r, g, b];
    }
}

#[cfg(target_arch = "x86_64")]
mod ssse3 {
    use std::arch::x86_64::*;

    #[target_feature(enable = "ssse3")]
    fn mask() -> __m128i {
        // Pack the four pixels into the low twelve bytes.
        _mm_setr_epi8(2, 1, 0, 6, 5, 4, 10, 9, 8, 14, 13, 12, -1, -1, -1, -1)
    }

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn equal(bgrx: &[u8], rgb: &[u8]) -> bool {
        let shuf = mask();
        let mut i = 0;
        while i + 6 <= bgrx.len() / 4 {
            // SAFETY: Six pixels leave at least 16 bytes on both sides.
            // Compare only the 12 packed bytes; the next group starts there.
            let eq = unsafe {
                let a = _mm_loadu_si128(bgrx.as_ptr().add(i * 4).cast());
                let b = _mm_loadu_si128(rgb.as_ptr().add(i * 3).cast());
                _mm_cmpeq_epi8(_mm_shuffle_epi8(a, shuf), b)
            };
            if _mm_movemask_epi8(eq) & 0xfff != 0xfff {
                return false;
            }
            i += 4;
        }
        super::equal(&bgrx[i * 4..], &rgb[i * 3..], false)
    }

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn swizzle(dst: *mut u8, src: &[u8]) -> usize {
        let shuf = mask();
        let mut i = 0;
        while i + 6 <= src.len() / 4 {
            // SAFETY: The disjoint RGB destination has at least six pixels
            // left. The next group or scalar tail overwrites four spare bytes.
            unsafe {
                let a = _mm_loadu_si128(src.as_ptr().add(i * 4).cast());
                _mm_storeu_si128(dst.add(i * 3).cast(), _mm_shuffle_epi8(a, shuf));
            }
            i += 4;
        }
        i
    }

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn append(dst: &mut Vec<u8>, src: &[u8]) {
        let start = dst.len();
        dst.reserve(src.len() / 4 * 3);
        // SAFETY: reserved a writable RGB row past the end of dst.
        let pixels = unsafe { swizzle(dst.as_mut_ptr().add(start), src) };
        // SAFETY: Publish only the complete RGB pixels written above.
        unsafe {
            dst.set_len(start + pixels * 3);
        }
        super::append(dst, &src[pixels * 4..], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgrx_rows_ignore_unused_bytes_and_match_scalar_rgb_for_every_tail() {
        for width in (1..=41).chain([1919, 1920, 1921, 3839, 3840]) {
            let stride = width as usize * 4;
            let size = (width, 5);
            let mut bytes = (0..stride * 5)
                .map(|i| (i * 89 + 17) as u8)
                .collect::<Vec<_>>();
            let read = |src: &[u8], prev: Option<&mut Arc<RgbImage>>| {
                convert(size, src.chunks_exact(stride), prev)
            };
            let mut original = Arc::new(read(&bytes, None).unwrap());
            let scalar = convert_rows(size, bytes.chunks_exact(stride), None, false);
            assert_eq!(Some(original.as_ref()), scalar.as_ref());
            assert_eq!(original.get_pixel(0, 0).0, [bytes[2], bytes[1], bytes[0]]);
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel[3] ^= 0xff;
            }
            assert!(read(&bytes, Some(&mut original)).is_none());
            assert_eq!(read(&bytes, None).as_ref(), Some(original.as_ref()));
            // All color bytes in short rows, both ends of full-width rows.
            for i in
                (0..stride).filter(|&i| i % 4 != 3 && (width <= 41 || i < 16 || i + 32 >= stride))
            {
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
        let pixels = [1, 2, 3, 0].repeat(16);
        let next = convert(
            (8, 2),
            pixels.as_chunks::<32>().0.iter().map(|p| p.as_slice()),
            Some(&mut original),
        )
        .unwrap();
        assert_eq!(next.get_pixel(0, 1).0, [3, 2, 1]);
        assert_eq!(snapshot.upgrade().unwrap().get_pixel(0, 1).0, [0; 3]);
        drop(snapshot);
        let resized = convert(
            (4, 4),
            pixels.as_chunks::<16>().0.iter().map(|p| p.as_slice()),
            Some(&mut original),
        )
        .unwrap();
        assert_eq!(resized.dimensions(), (4, 4));
        assert_eq!(original.dimensions(), (8, 2));
    }
}
