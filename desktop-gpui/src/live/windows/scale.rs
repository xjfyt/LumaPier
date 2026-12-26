//! Exact box downsampling, with SIMD for 2:1, 3:2, 4:3, 5:4, 6:5 and 10:9.
//! For n input pixels producing n-1 outputs, each pixel spans two input
//! samples per axis. Its right-hand weights within the group are 1..n-1.
#[derive(Debug)]
pub(super) struct Scale {
    // Zero selects the fractional area filter with one row of accumulators.
    ratio: usize,
    width: usize,
    height: usize,
    out_height: usize,
    sums: Vec<[u64; 2]>,
}

impl Scale {
    pub(super) fn new((w, h): (i32, i32), (dw, dh): (i32, i32)) -> Option<Self> {
        // Keep the extra native surface bounded to a 4K frame, including portrait mode.
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) || w * h > 4096 * 2160 {
            return None;
        }
        // fit() rounds both axes to even dimensions. Accept this bounded
        // discrepancy, but not independent horizontal and vertical scaling.
        if !(1..=w).contains(&dw)
            || !(1..=h).contains(&dh)
            || (w, h) == (dw, dh)
            || (w * dh - h * dw).abs() > 2 * w.max(h)
        {
            return None;
        }
        let ratio = [2, 3, 4, 5, 6, 10]
            .into_iter()
            .find(|&n| w % n == 0 && h % n == 0 && w - w / n == dw && h - h / n == dh)
            .unwrap_or(0);
        let mut sums = Vec::new();
        if ratio == 0 {
            sums.try_reserve_exact(dw as usize).ok()?;
            sums.resize(dw as usize, [0; 2]);
        }
        Some(Self {
            ratio: ratio as usize,
            width: w as usize,
            height: h as usize,
            out_height: dh as usize,
            sums,
        })
    }

    // Footprints in integer units. With downscaling, a source pixel
    // is split between at most two destination pixels along either axis.
    // Pack B/R and G/X in 32-bit lanes. Even 255 * 4096 * 2160 fits.
    fn general<'a>(&mut self, mut rows: impl Iterator<Item = &'a [u8]>, dst: &mut [u8]) -> bool {
        let (w, h) = (self.width as u64, self.height as u64);
        let (dw, dh) = (self.sums.len() as u64, self.out_height as u64);
        if dst.len() != (dw * dh * 4) as usize {
            return false;
        }
        self.sums.fill([0; 2]);
        let d = w * h;
        // Exact floor division by d for 0..255.5*d: 256*d*d < 2^55.
        let inv = (1u64 << 55).div_ceil(d);
        let channel = |x: u64| ((((x & 0xffff_ffff) + d / 2) * inv) >> 55) as u8;
        let mut v = h;
        let mut off = 0;
        for _ in 0..h {
            let Some(row) = rows.next() else {
                return false;
            };
            if row.len() != self.width * 4 {
                return false;
            }
            let top = v.min(dh);
            let bottom = dh - top;
            let mut rem = w;
            let mut s = [0u64; 2];
            let mut xs = self.sums.iter_mut();
            for &pixel in row.as_chunks::<4>().0 {
                let p = u64::from(u32::from_le_bytes(pixel));
                let p = p | (p << 16);
                let br = p & 0x0000_00ff_0000_00ff;
                let gx = (p >> 8) & 0x0000_00ff_0000_00ff;
                let left = rem.min(dw);
                s[0] += br * left;
                s[1] += gx * left;
                rem -= left;
                if rem == 0 {
                    let Some(sum) = xs.next() else {
                        return false;
                    };
                    sum[0] += s[0] * top;
                    sum[1] += s[1] * top;
                    if v <= dh {
                        let [a, b] = *sum;
                        dst[off..off + 4].copy_from_slice(&[
                            channel(a),
                            channel(b),
                            channel(a >> 32),
                            channel(b >> 32),
                        ]);
                        off += 4;
                        *sum = [s[0] * bottom, s[1] * bottom];
                    }
                    let right = dw - left;
                    s = [br * right, gx * right];
                    rem = w - right;
                }
            }
            v = if v <= dh { h - bottom } else { v - dh };
        }
        off == dst.len()
    }

    pub(super) fn write<'a>(
        &mut self,
        rows: impl Iterator<Item = &'a [u8]>,
        dst: &mut [u8],
    ) -> bool {
        #[cfg(target_arch = "x86_64")]
        let fast = std::is_x86_feature_detected!("ssse3");
        #[cfg(not(target_arch = "x86_64"))]
        let fast = false;
        self.convert(rows, dst, fast)
    }

    fn convert<'a>(
        &mut self,
        mut rows: impl Iterator<Item = &'a [u8]>,
        dst: &mut [u8],
        fast: bool,
    ) -> bool {
        if self.ratio == 0 {
            return self.general(rows, dst);
        }
        let n = self.ratio;
        let stride = self.width / n * (n - 1) * 4;
        if dst.len() != self.height / n * (n - 1) * stride {
            return false;
        }
        let mut out = dst.chunks_exact_mut(stride);
        for _ in 0..self.height / n {
            let Some(mut a) = rows.next() else {
                return false;
            };
            if a.len() != self.width * 4 {
                return false;
            }
            for k in 1..n {
                let (Some(b), Some(to)) = (rows.next(), out.next()) else {
                    return false;
                };
                if b.len() != a.len() {
                    return false;
                }
                match n {
                    2 => row::<2>(a, b, to, k, fast),
                    3 => row::<3>(a, b, to, k, fast),
                    4 => row::<4>(a, b, to, k, fast),
                    5 => row::<5>(a, b, to, k, fast),
                    6 => row::<6>(a, b, to, k, fast),
                    10 => row::<10>(a, b, to, k, fast),
                    _ => return false,
                }
                a = b;
            }
        }
        true
    }
}

fn row<const N: usize>(a: &[u8], b: &[u8], to: &mut [u8], k: usize, _fast: bool) {
    #[cfg(target_arch = "x86_64")]
    let start = if _fast {
        // SAFETY: Checked the feature and row sizes once per frame and row.
        unsafe { vector::<N>(a, b, to, k) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let start = 0;
    for (x, pixel) in to.as_chunks_mut::<4>().0.iter_mut().enumerate().skip(start) {
        let r = x % (N - 1) + 1;
        let i = (x + x / (N - 1)) * 4;
        for (c, channel) in pixel.iter_mut().enumerate() {
            let sample = |s: &[u8]| usize::from(s[i + c]) * (N - r) + usize::from(s[i + c + 4]) * r;
            *channel = ((sample(a) * (N - k) + sample(b) * k + N * N / 2) / (N * N)) as u8;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
unsafe fn vector<const N: usize>(a: &[u8], b: &[u8], to: &mut [u8], k: usize) -> usize {
    use std::arch::x86_64::*;
    let mask = if N == 2 {
        _mm_setr_epi8(0, 4, 1, 5, 2, 6, 3, 7, 8, 12, 9, 13, 10, 14, 11, 15)
    } else {
        _mm_setr_epi8(0, 4, 1, 5, 2, 6, 3, 7, 4, 8, 5, 9, 6, 10, 7, 11)
    };
    // Repeated pairs of signed byte weights for the four channels.
    let weights = |r: usize| _mm_set1_epi16(((r << 8) | (N - r)) as i16);
    let filter = |top, bottom, mask, weights| {
        let first = _mm_maddubs_epi16(_mm_shuffle_epi8(top, mask), weights);
        let second = _mm_maddubs_epi16(_mm_shuffle_epi8(bottom, mask), weights);
        let scale = |x, count| _mm_mullo_epi16(x, _mm_set1_epi16(count as i16));
        let sum = _mm_add_epi16(scale(first, N - k), scale(second, k));
        let biased = _mm_add_epi16(sum, _mm_set1_epi16((N * N / 2) as i16));
        // After dividing by four for even N, the reciprocal multiplies
        // below divide by 9 or 25 exactly over the full input range.
        let x = if N.is_multiple_of(2) {
            _mm_srli_epi16::<2>(biased)
        } else {
            biased
        };
        match N {
            2 => x,
            4 => _mm_srli_epi16::<2>(x),
            3 | 6 => _mm_mulhi_epu16(x, _mm_set1_epi16(7282)),
            _ => _mm_srli_epi16::<1>(_mm_mulhi_epu16(x, _mm_set1_epi16(5243))),
        }
    };
    let (step, output) = if N == 2 { (4, 2) } else { (N, N - 1) };
    let pairs = output / 2;
    let (mut i, mut x) = (0, 0);
    // Each pair uses a 16-byte load. Odd source groups can leave one
    // final group too short for that load, handled by the scalar tail.
    while i + (pairs + 1) * 8 <= a.len() {
        for j in 0..pairs {
            // SAFETY: Both source rows have the same checked length.
            // Each complete group writes exactly output * 4 bytes.
            unsafe {
                let top = _mm_loadu_si128(a.as_ptr().add(i + 8 * j).cast());
                let bottom = _mm_loadu_si128(b.as_ptr().add(i + 8 * j).cast());
                let r = 2 * j + 1;
                let right = (r + 1).min(N - 1);
                let pair = filter(
                    top,
                    bottom,
                    mask,
                    _mm_unpacklo_epi64(weights(r), weights(right)),
                );
                let dst = to.as_mut_ptr().add(x * 4 + 8 * j);
                _mm_storel_epi64(dst.cast(), _mm_packus_epi16(pair, pair));
                if output % 2 == 1 && j + 1 == pairs {
                    let end =
                        _mm_setr_epi8(8, 12, 9, 13, 10, 14, 11, 15, -1, -1, -1, -1, -1, -1, -1, -1);
                    let last = filter(top, bottom, end, weights(N - 1));
                    dst.add(8)
                        .cast::<i32>()
                        .write_unaligned(_mm_cvtsi128_si32(_mm_packus_epi16(last, last)));
                }
            }
        }
        i += 4 * step;
        x += output;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ratios_validate_both_axes_and_storage() {
        assert!(Scale::new((3840, 2160), (1920, 1080)).is_some());
        assert!(Scale::new((2560, 1440), (1920, 1080)).is_some());
        assert!(Scale::new((1920, 1080), (1280, 720)).is_some());
        assert!(Scale::new((1920, 1080), (1600, 900)).is_some());
        assert!(Scale::new((1600, 900), (1280, 720)).is_some());
        assert!(Scale::new((1920, 1200), (1728, 1080)).is_some());
        assert!(Scale::new((2560, 1440), (1920, 900)).is_none());
        assert!(Scale::new((1920, 1080), (1920, 1080)).is_none());
        assert!(Scale::new((0, 0), (0, 0)).is_none());
        assert!(Scale::new((4096, 4096), (2048, 2048)).is_none());
        let mut scale = Scale::new((4, 4), (3, 3)).unwrap();
        assert!(!scale.write([0; 64].chunks_exact(16), &mut [0; 35]));
        assert!(!scale.write([0; 64].chunks_exact(15), &mut [0; 36]));
        assert!(!scale.write([0; 48].chunks_exact(16), &mut [0; 36]));
    }

    #[test]
    fn exact_box_coverage_matches_scalar_with_misaligned_rows_and_tails() {
        for n in [2, 3, 4, 5, 6, 10] {
            for groups in (1..=21).chain([1920 / n, 3840 / n]) {
                let w = groups * n;
                let h = n * 3;
                let stride = 4 * w + 13;
                let len = (w - w / n) * (h - h / n) * 4;
                let mut scale = Scale::new(
                    (w as i32, h as i32),
                    ((w - w / n) as i32, (h - h / n) as i32),
                )
                .unwrap();
                let mut seed = 107u32;
                let data: Vec<u8> = (0..h * stride)
                    .map(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed >> 24) as u8
                    })
                    .collect();
                let rows = || data.chunks_exact(stride).map(|r| &r[3..3 + w * 4]);
                let mut scalar = vec![0; len];
                let mut actual = vec![189; len + 5];
                assert!(scale.convert(rows(), &mut scalar, false));
                assert!(scale.write(rows(), &mut actual[1..=len]));
                assert_eq!(actual[0], 189);
                assert_eq!(actual[len + 1..], [189; 4]);
                assert_eq!(actual[1..=len], scalar[..]);
            }
        }
        for x in 0u32..=2299 {
            assert_eq!(x / 9, (x * 7282) >> 16);
        }
        for x in 0u32..=6387 {
            assert_eq!(x / 25, (x * 5243) >> 17);
        }
        let mut map = Scale::new((4, 4), (3, 3)).unwrap();
        let mut src = [0; 64];
        src[0..4].copy_from_slice(&[255, 128, 64, 0]);
        let mut out = [0; 36];
        assert!(map.write(src.chunks_exact(16), &mut out));
        assert_eq!(&out[..4], &[143, 72, 36, 0]);
        assert_eq!(out[4..], [0; 32]);
    }

    #[test]
    fn fractional_coverage_uses_every_pixel_and_resets_after_a_short_read() {
        for (w, h, dw, dh) in [
            (7, 5, 4, 3),
            (9, 4, 5, 2),
            (12, 9, 4, 3),
            (32, 18, 8, 4),
            (3, 5, 2, 3),
        ] {
            let src: Vec<u8> = (0..w * h * 4).map(|i| (i * 127 + i / 13) as u8).collect();
            let mut dst = vec![0; dw * dh * 4];
            let mut scale = Scale::new((w as i32, h as i32), (dw as i32, dh as i32)).unwrap();
            assert!(!scale.write(src.chunks_exact(w * 4).take(h - 1), &mut dst));
            assert!(scale.write(src.chunks_exact(w * 4), &mut dst));
            // Independent reference using the full product grid.
            for y in 0..dh {
                for x in 0..dw {
                    for c in 0..4 {
                        let mut sum = 0;
                        for j in y * h..(y + 1) * h {
                            for i in x * w..(x + 1) * w {
                                sum += usize::from(src[((j / dh) * w + i / dw) * 4 + c]);
                            }
                        }
                        assert_eq!(
                            dst[(y * dw + x) * 4 + c],
                            ((sum + w * h / 2) / (w * h)) as u8
                        );
                    }
                }
            }
        }
    }
}
