//! Read top-down BGR24 scanlines without comparing their DIB padding.
//! Unchanged frames allocate nothing. On a sparse update we copy runs of
//! unchanged RGB rows together and swizzle only changed rows.
use image::RgbImage;

pub(super) fn convert<'a>(
    size: (u32, u32),
    rows: impl Iterator<Item = &'a [u8]>,
    previous: Option<&RgbImage>,
) -> Option<RgbImage> {
    #[cfg(target_arch = "x86_64")]
    let simd = std::is_x86_feature_detected!("ssse3");
    #[cfg(not(target_arch = "x86_64"))]
    let simd = false;
    convert_rows(size, rows, previous, simd)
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
    pub(super) unsafe fn append(dst: &mut Vec<u8>, src: &[u8]) {
        let start = dst.len();
        dst.reserve(src.len());
        let shuf = mask();
        let mut i = 0;
        while i + 16 <= src.len() {
            // SAFETY: Each unaligned load/store stays within the scanline and
            // dst's reserved space. The source is never part of dst.
            unsafe {
                let a = _mm_loadu_si128(src.as_ptr().add(i).cast());
                _mm_storeu_si128(
                    dst.as_mut_ptr().add(start + i).cast(),
                    _mm_shuffle_epi8(a, shuf),
                );
            }
            i += 15;
        }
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
            let read = |src: &[u8], prev: Option<&RgbImage>| {
                convert(
                    size,
                    src.chunks_exact(stride).map(|line| &line[..row]),
                    prev,
                )
            };
            let original = read(&bytes, None).unwrap();
            let scalar = convert_rows(
                size,
                bytes.chunks_exact(stride).map(|line| &line[..row]),
                None,
                false,
            );
            assert_eq!(Some(&original), scalar.as_ref());
            assert_eq!(original.get_pixel(0, 0).0, [bytes[2], bytes[1], bytes[0]]);
            if stride > row {
                bytes[row] ^= 1;
            }
            assert!(read(&bytes, Some(&original)).is_none());
            // Include every possible ignored byte of overlapping SIMD loads.
            for i in 0..row {
                let j = stride * (i % 5) + i;
                bytes[j] ^= 1;
                let changed = read(&bytes, Some(&original)).unwrap();
                assert_eq!(Some(changed), read(&bytes, None));
                bytes[j] ^= 1;
            }
            assert_eq!(read(&bytes, None), Some(original));
        }
    }
}
