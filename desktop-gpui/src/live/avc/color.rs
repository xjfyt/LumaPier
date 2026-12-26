//! Packed RGB24 → NV12 → opaque BGRA. BT.709 studio range, Q8 coefficients.
//! Average chroma over a 2×2 block before rounding, including at row edges.

pub(super) fn to_nv12(rgb: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    assert!(w > 0 && h > 0 && (w | h) & 1 == 0);
    assert_eq!(
        Some(rgb.len()),
        w.checked_mul(h).and_then(|n| n.checked_mul(3))
    );
    let n = rgb.len() / 3;
    assert_eq!(dst.len(), n + n / 2);
    let (y, uv) = dst.split_at_mut(n);
    for ((src, luma), chroma) in rgb
        .chunks_exact(w * 6)
        .zip(y.chunks_exact_mut(w * 2))
        .zip(uv.chunks_exact_mut(w))
    {
        let (a, b) = src.split_at(w * 3);
        let (ya, yb) = luma.split_at_mut(w);
        #[cfg(target_arch = "x86_64")]
        let x = if is_x86_feature_detected!("ssse3") {
            // SAFETY: the row slices hold exactly w pixels and SSSE3 is present.
            unsafe { simd::encode(a, b, ya, yb, chroma) }
        } else {
            0
        };
        #[cfg(not(target_arch = "x86_64"))]
        let x = 0;
        encode_tail(
            &a[x * 3..],
            &b[x * 3..],
            &mut ya[x..],
            &mut yb[x..],
            &mut chroma[x..],
        );
    }
}

fn encode_tail(a: &[u8], b: &[u8], ya: &mut [u8], yb: &mut [u8], uv: &mut [u8]) {
    for x in (0..uv.len()).step_by(2) {
        let (mut u, mut v) = (0, 0);
        for i in x..x + 2 {
            for (src, y) in [(a, &mut ya[i]), (b, &mut yb[i])] {
                let r = i32::from(src[i * 3]);
                let g = i32::from(src[i * 3 + 1]);
                let b = i32::from(src[i * 3 + 2]);
                *y = (16 + ((47 * r + 157 * g + 16 * b + 128) >> 8)) as u8;
                u += -26 * r - 86 * g + 112 * b;
                v += 112 * r - 102 * g - 10 * b;
            }
        }
        uv[x] = (128 + ((u + 512) >> 10)) as u8;
        uv[x + 1] = (128 + ((v + 512) >> 10)) as u8;
    }
}

pub(super) fn to_bgra(nv12: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    assert!(w > 0 && h > 0 && (w | h) & 1 == 0);
    assert_eq!(
        Some(dst.len()),
        w.checked_mul(h).and_then(|n| n.checked_mul(4))
    );
    let n = dst.len() / 4;
    assert_eq!(nv12.len(), n + n / 2);
    let (y, uv) = nv12.split_at(n);
    #[cfg(target_arch = "x86_64")]
    // Full blocks up to 1080p improved frame times in the desktop replay.
    // Keep the SSE2 path for larger frames and partial blocks.
    let use_avx2 = w.is_multiple_of(16) && n <= 1920 * 1080 && is_x86_feature_detected!("avx2");
    for ((src, chroma), row) in y
        .chunks_exact(w * 2)
        .zip(uv.chunks_exact(w))
        .zip(dst.chunks_exact_mut(w * 8))
    {
        let (a, b) = src.split_at(w);
        let (da, db) = row.split_at_mut(w * 4);
        #[cfg(target_arch = "x86_64")]
        let x = if use_avx2 {
            // SAFETY: AVX2 is present. Both output rows hold w BGRA pixels.
            unsafe { simd::decode_avx2(a, b, chroma, da, db) }
        } else {
            // SAFETY: SSE2 is baseline on x86-64. Rows have matching widths.
            unsafe { simd::decode(a, b, chroma, da, db) }
        };
        #[cfg(not(target_arch = "x86_64"))]
        let x = 0;
        for (luma, d) in [(a, da), (b, db)] {
            decode_tail(&luma[x..], &chroma[x..], &mut d[x * 4..]);
        }
    }
}

fn decode_tail(y: &[u8], uv: &[u8], dst: &mut [u8]) {
    let byte = |v: i32| (v >> 8).clamp(0, 255) as u8;
    for (x, pixel) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let y = 298 * (i32::from(y[x]) - 16) + 128;
        let u = i32::from(uv[x & !1]) - 128;
        let v = i32::from(uv[x | 1]) - 128;
        pixel.copy_from_slice(&[
            byte(y + 541 * u),
            byte(y - 55 * u - 136 * v),
            byte(y + 459 * v),
            255,
        ]);
    }
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use std::arch::x86_64::*;

    #[target_feature(enable = "ssse3")]
    pub(super) unsafe fn encode(
        a: &[u8],
        b: &[u8],
        ya: &mut [u8],
        yb: &mut [u8],
        uv: &mut [u8],
    ) -> usize {
        let end = uv.len() & !7;
        let zero = _mm_setzero_si128();
        for x in (0..end).step_by(8) {
            // SAFETY: overlapping 16-byte loads span exactly 24 bytes.
            // Stores span 8 bytes, and x+8 never exceeds the row width.
            unsafe {
                let row = |src: &[u8], y: &mut [u8]| {
                    let p = src.as_ptr().add(x * 3);
                    let lo = _mm_loadu_si128(p.cast());
                    let hi = _mm_loadu_si128(p.add(8).cast());
                    // The duplicate green lane splits 157 into 80+77.
                    // Neither adjacent unsigned × signed sum exceeds i16.
                    let shuffle = _mm_setr_epi8(0, 1, 2, 1, 3, 4, 5, 4, 6, 7, 8, 7, 9, 10, 11, 10);
                    let a = _mm_shuffle_epi8(lo, shuffle);
                    let b = _mm_shuffle_epi8(hi, _mm_add_epi8(shuffle, _mm_set1_epi8(4)));
                    let dot = |coeff: [i8; 4]| {
                        let c = _mm_set1_epi32(i32::from_ne_bytes(coeff.map(|k| k as u8)));
                        _mm_hadd_epi16(_mm_maddubs_epi16(a, c), _mm_maddubs_epi16(b, c))
                    };
                    let l = _mm_srli_epi16::<8>(_mm_add_epi16(
                        dot([47, 80, 16, 77]),
                        _mm_set1_epi16(128 + 16 * 256),
                    ));
                    _mm_storel_epi64(y.as_mut_ptr().add(x).cast(), _mm_packus_epi16(l, zero));
                    let sum = |c| _mm_madd_epi16(dot(c), _mm_set1_epi16(1));
                    (sum([-26, -86, 112, 0]), sum([112, -102, -10, 0]))
                };
                let (u, v) = row(a, ya);
                let (u2, v2) = row(b, yb);
                let avg = |x, y| {
                    _mm_srai_epi32::<10>(_mm_add_epi32(
                        _mm_add_epi32(x, y),
                        _mm_set1_epi32(128 * 1024 + 512),
                    ))
                };
                let u = avg(u, u2);
                let v = avg(v, v2);
                let pairs = _mm_packs_epi32(_mm_unpacklo_epi32(u, v), _mm_unpackhi_epi32(u, v));
                _mm_storel_epi64(uv.as_mut_ptr().add(x).cast(), _mm_packus_epi16(pairs, zero));
            }
        }
        end
    }

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn decode_avx2(
        a: &[u8],
        b: &[u8],
        uv: &[u8],
        da: &mut [u8],
        db: &mut [u8],
    ) -> usize {
        let end = uv.len() & !15;
        let coeff = |u: i16, v: i16| _mm256_set1_epi32(i32::from(u as u16) | (i32::from(v) << 16));
        // SAFETY: each load reads 16 complete Y or UV bytes and each
        // output row gets two adjacent 32-byte stores per 16 pixels.
        unsafe {
            for x in (0..end).step_by(16) {
                let read =
                    |p: &[u8]| _mm256_cvtepu8_epi16(_mm_loadu_si128(p.as_ptr().add(x).cast()));
                let pairs = _mm256_sub_epi16(read(uv), _mm256_set1_epi16(128));
                let blue = _mm256_madd_epi16(pairs, coeff(541, 0));
                let green = _mm256_madd_epi16(pairs, coeff(-55, -136));
                let red = _mm256_madd_epi16(pairs, coeff(0, 459));
                let row = |src: &[u8], dst: &mut [u8]| {
                    let y = read(src);
                    let c = coeff(298, 128 - 16 * 298);
                    let one = _mm256_set1_epi16(1);
                    let l = _mm256_madd_epi16(_mm256_unpacklo_epi16(y, one), c);
                    let h = _mm256_madd_epi16(_mm256_unpackhi_epi16(y, one), c);
                    // Saturating the Q8 result to u16 before taking the
                    // high byte exactly matches clamping the shifted result.
                    let channel = |v| {
                        _mm256_packus_epi32(
                            _mm256_add_epi32(l, _mm256_unpacklo_epi32(v, v)),
                            _mm256_add_epi32(h, _mm256_unpackhi_epi32(v, v)),
                        )
                    };
                    let high = _mm256_set1_epi16(-256);
                    let bg = _mm256_or_si256(
                        _mm256_srli_epi16::<8>(channel(blue)),
                        _mm256_and_si256(channel(green), high),
                    );
                    let ra = _mm256_or_si256(_mm256_srli_epi16::<8>(channel(red)), high);
                    let lo = _mm256_unpacklo_epi16(bg, ra);
                    let hi = _mm256_unpackhi_epi16(bg, ra);
                    // Each low (high) half has pixels 0..4 (4..8) of its lane.
                    let p = dst.as_mut_ptr().add(x * 4);
                    _mm256_storeu_si256(p.cast(), _mm256_permute2x128_si256::<0x20>(lo, hi));
                    _mm256_storeu_si256(
                        p.add(32).cast(),
                        _mm256_permute2x128_si256::<0x31>(lo, hi),
                    );
                };
                row(a, da);
                row(b, db);
            }
        }
        end
    }

    pub(super) unsafe fn decode(
        a: &[u8],
        b: &[u8],
        uv: &[u8],
        da: &mut [u8],
        db: &mut [u8],
    ) -> usize {
        let end = uv.len() & !7;
        // SAFETY: x+8 stays within each row. Read 8 Y or UV bytes
        // per load, write 2×16 bytes to the matching 8-pixel BGRA block.
        unsafe {
            let zero = _mm_setzero_si128();
            let coeff = |u: i16, v: i16| _mm_set1_epi32(i32::from(u as u16) | (i32::from(v) << 16));
            for x in (0..end).step_by(8) {
                let read =
                    |p: &[u8]| _mm_unpacklo_epi8(_mm_loadl_epi64(p.as_ptr().add(x).cast()), zero);
                let pairs = _mm_sub_epi16(read(uv), _mm_set1_epi16(128));
                let blue = _mm_madd_epi16(pairs, coeff(541, 0));
                let green = _mm_madd_epi16(pairs, coeff(-55, -136));
                let red = _mm_madd_epi16(pairs, coeff(0, 459));
                let row = |src: &[u8], dst: &mut [u8]| {
                    let y = read(src);
                    let c = coeff(298, 128 - 16 * 298);
                    let one = _mm_set1_epi16(1);
                    let l = _mm_madd_epi16(_mm_unpacklo_epi16(y, one), c);
                    let h = _mm_madd_epi16(_mm_unpackhi_epi16(y, one), c);
                    let channel = |v| {
                        _mm_packs_epi32(
                            _mm_srai_epi32::<8>(_mm_add_epi32(l, _mm_unpacklo_epi32(v, v))),
                            _mm_srai_epi32::<8>(_mm_add_epi32(h, _mm_unpackhi_epi32(v, v))),
                        )
                    };
                    let bg = _mm_packus_epi16(channel(blue), channel(green));
                    let r = _mm_packus_epi16(channel(red), zero);
                    let bg = _mm_unpacklo_epi8(bg, _mm_srli_si128::<8>(bg));
                    let ra = _mm_unpacklo_epi8(r, _mm_set1_epi8(-1));
                    let p = dst.as_mut_ptr().add(x * 4);
                    _mm_storeu_si128(p.cast(), _mm_unpacklo_epi16(bg, ra));
                    _mm_storeu_si128(p.add(16).cast(), _mm_unpackhi_epi16(bg, ra));
                };
                row(a, &mut da[..]);
                row(b, &mut db[..]);
            }
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_range_and_channel_order() {
        // Duplicate each primary into a full chroma block.
        let row: Vec<_> = [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
        ]
        .into_iter()
        .flat_map(|rgb| rgb.repeat(2))
        .collect();
        let mut nv = [0; 30];
        to_nv12(&row.repeat(2), 10, 2, &mut nv);
        assert_eq!(nv[..10], [16, 16, 235, 235, 63, 63, 172, 172, 32, 32]);
        assert_eq!(nv[20..], [128, 128, 128, 128, 102, 240, 42, 26, 240, 118]);
        let mut bgra = [0; 80];
        to_bgra(&nv, 10, 2, &mut bgra);
        for (pixel, rgb) in bgra
            .as_chunks::<4>()
            .0
            .iter()
            .zip(row.as_chunks::<3>().0.iter().cycle())
        {
            assert_eq!(pixel[3], 255);
            for i in 0..3 {
                assert!(pixel[i].abs_diff(rgb[2 - i]) <= 2);
            }
        }
    }

    #[test]
    fn simd_matches_scalar_on_unaligned_rows_and_full_range_chroma() {
        let mut seed = 37u32;
        let mut bytes = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8
                })
                .collect()
        };
        for w in [
            2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 66, 256, 1918, 1920,
        ] {
            let h = 6;
            let n = w * h;
            let rgb = bytes(n * 3 + 1);
            let rgb = &rgb[1..];
            let mut got = vec![0; n * 3 / 2];
            let mut expected = got.clone();
            to_nv12(rgb, w, h, &mut got);
            let (y, uv) = expected.split_at_mut(n);
            for row in 0..h / 2 {
                let (a, b) = rgb[row * w * 6..(row + 1) * w * 6].split_at(w * 3);
                let (ya, yb) = y[row * w * 2..(row + 1) * w * 2].split_at_mut(w);
                encode_tail(a, b, ya, yb, &mut uv[row * w..(row + 1) * w]);
            }
            assert_eq!(got, expected);
            // Exercise clipping outside nominal video range too.
            let nv = bytes(n * 3 / 2);
            let mut got = vec![0; n * 4];
            let mut expected = got.clone();
            to_bgra(&nv, w, h, &mut got);
            let (y, uv) = nv.split_at(n);
            for row in 0..h {
                decode_tail(
                    &y[row * w..],
                    &uv[row / 2 * w..],
                    &mut expected[row * w * 4..(row + 1) * w * 4],
                );
            }
            assert_eq!(got, expected);
            // Exercise the fallback even on AVX2 machines, including rows
            // where production dispatch would only use full AVX2 blocks.
            #[cfg(target_arch = "x86_64")]
            for row in 0..h / 2 {
                let (a, b) = y[row * w * 2..(row + 1) * w * 2].split_at(w);
                let uv = &uv[row * w..(row + 1) * w];
                let mut pair = vec![0x5a; w * 8 + 2];
                let (da, db) = pair[1..=w * 8].split_at_mut(w * 4);
                // SAFETY: two complete, equally sized rows on x86-64.
                let x = unsafe { simd::decode(a, b, uv, da, db) };
                decode_tail(&a[x..], &uv[x..], &mut da[x * 4..]);
                decode_tail(&b[x..], &uv[x..], &mut db[x * 4..]);
                assert_eq!(pair[1..=w * 8], expected[row * w * 8..(row + 1) * w * 8]);
                assert_eq!([pair[0], pair[w * 8 + 1]], [0x5a; 2]);
            }
        }
    }
}
