//! Separable area reduction of a packed, opaque four-channel desktop.
//! Compile only for x86_64. Other machines and scales use the existing path.
use std::arch::x86_64::*;

#[derive(Clone, Copy)]
struct Tap {
    from: usize,
    weights: [u8; 4],
}

// At most 3 source pixels wide, a footprint spans at most 4 samples.
// Quantizing cumulative coverage keeps the four weights summing to 256.
// Move the final read back into the row, inserting zero-weight taps.
fn tap(n: usize, m: usize, i: usize) -> Tap {
    let from = (i * n / m).min(n - 4);
    let mut prev = 0;
    let weights = std::array::from_fn(|j| {
        let x = ((from + j + 1) * m).saturating_sub(i * n).min(n);
        let at = (x * 256 + n / 2) / n;
        let diff = at - prev;
        prev = at;
        diff as u8
    });
    debug_assert_eq!(prev, 256);
    Tap { from, weights }
}

#[repr(align(32))]
struct Block {
    weights: [[u32; 8]; 4],
    from: [u16; 8],
    dst: usize,
}

pub(super) struct Plan {
    w: usize,
    h: usize,
    dw: usize,
    dh: usize,
    x: Vec<Block>,
    y: Vec<Tap>,
    row: Vec<u8>,
}
impl Plan {
    pub(super) fn new(w: usize, h: usize, dw: usize, dh: usize) -> Option<Self> {
        if !is_x86_feature_detected!("avx2")
            || !(8..=4096).contains(&w)
            || !(8..=4096).contains(&h)
            || !(8..=w).contains(&dw)
            || !(8..=h).contains(&dh)
            || dw * 3 < w
            || dh * 3 < h
            || 10 * dw > 9 * w
            || 10 * dh > 9 * h
        {
            return None;
        }
        let mut x = Vec::new();
        x.try_reserve_exact(dw.div_ceil(8)).ok()?;
        for s in (0..dw).step_by(8) {
            // Recompute the last vector on a partial block. Both loads
            // and stores stay inside the actual, unpadded row.
            let dst = s.min(dw - 8);
            let taps: [_; 8] = std::array::from_fn(|k| tap(w, dw, dst + k));
            // Each 128-bit lane reads one four-pixel source window.
            let weights = std::array::from_fn(|k| {
                std::array::from_fn(|j| u32::from_ne_bytes(taps[k + j / 4 * 4].weights))
            });
            let from = taps.map(|t| (t.from * 4) as u16);
            x.push(Block {
                weights,
                from,
                dst: dst * 4,
            });
        }
        let mut y = Vec::new();
        y.try_reserve_exact(dh).ok()?;
        y.extend((0..dh).map(|i| tap(h, dh, i)));
        let mut row = Vec::new();
        row.try_reserve_exact(w * 4).ok()?;
        row.resize(w * 4, 0);
        Some(Self {
            w,
            h,
            dw,
            dh,
            x,
            y,
            row,
        })
    }
    pub(super) fn render(&mut self, src: &[u8]) -> Option<Vec<u8>> {
        if src.len() != self.w * self.h * 4 {
            return None;
        }
        let size = self.dw * self.dh * 4;
        let mut dst = Vec::new();
        dst.try_reserve_exact(size).ok()?;
        // SAFETY: new checked AVX2 and all offsets. The loop writes
        // every row in 8-pixel blocks, overlapping the last block as
        // necessary. No byte is read before writing or exposed on panic.
        unsafe {
            self.run(src, dst.as_mut_ptr());
            dst.set_len(size);
        }
        Some(dst)
    }

    #[cfg(test)]
    fn resize(&mut self, src: &[u8], dst: &mut [u8]) -> bool {
        if src.len() != self.w * self.h * 4 || dst.len() != self.dw * self.dh * 4 {
            return false;
        }
        // SAFETY: new checks the CPU, dimensions and offsets. The caller
        // supplied complete, disjoint source and destination images.
        unsafe { self.run(src, dst.as_mut_ptr()) };
        true
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run(&mut self, src: &[u8], dst: *mut u8) {
        unsafe {
            for (index, &t) in self.y.iter().enumerate() {
                let top = src.as_ptr().add(t.from * self.w * 4);
                match t.weights {
                    [_, _, 0, 0] => {
                        vertical::<2>(top, &mut self.row, t);
                    }
                    [_, _, _, 0] => {
                        vertical::<3>(top, &mut self.row, t);
                    }
                    _ => vertical::<4>(top, &mut self.row, t),
                }
                horizontal(self.row.as_ptr(), &self.x, dst.add(index * self.dw * 4));
            }
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn vertical<const N: usize>(src: *const u8, row: &mut [u8], t: Tap) {
    unsafe {
        let stride = row.len();
        let [w0, w1, w2, w3] = t.weights;
        let wa = _mm256_set1_epi16(i16::from_le_bytes([w0, w1]));
        let wb = _mm256_set1_epi16(i16::from_le_bytes([w2, w3]));
        // Center bytes at 0. The weighted sum fits in [-32768, 32512].
        let bias = _mm256_set1_epi8(-128);
        let mut mix = |x: usize| {
            let load = |i| _mm256_loadu_si256(src.add(x + i * stride).cast());
            let from = |i| _mm256_xor_si256(load(i), bias);
            let (a, b) = (from(0), from(1));
            if N == 2 && w0 == 128 {
                _mm256_storeu_si256(
                    row.as_mut_ptr().add(x).cast(),
                    _mm256_xor_si256(_mm256_avg_epu8(load(0), load(1)), bias),
                );
                return;
            }
            let mut lo = _mm256_maddubs_epi16(wa, _mm256_unpacklo_epi8(a, b));
            let mut hi = _mm256_maddubs_epi16(wa, _mm256_unpackhi_epi8(a, b));
            if N > 2 {
                let (c, d) = (
                    from(2),
                    if N == 4 {
                        from(3)
                    } else {
                        _mm256_setzero_si256()
                    },
                );
                lo = _mm256_add_epi16(lo, _mm256_maddubs_epi16(wb, _mm256_unpacklo_epi8(c, d)));
                hi = _mm256_add_epi16(hi, _mm256_maddubs_epi16(wb, _mm256_unpackhi_epi8(c, d)));
            }
            let round = |v| _mm256_srai_epi16::<8>(_mm256_add_epi16(v, _mm256_set1_epi16(128)));
            let values = _mm256_packs_epi16(round(lo), round(hi));
            _mm256_storeu_si256(row.as_mut_ptr().add(x).cast(), values);
        };
        for x in 0..stride / 32 {
            mix(x * 32);
        }
        if !stride.is_multiple_of(32) {
            mix(stride - 32)
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn horizontal(src: *const u8, blocks: &[Block], dst: *mut u8) {
    unsafe {
        let mask = _mm256_broadcastsi128_si256(_mm_setr_epi8(
            0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15,
        ));
        for b in blocks {
            let mix = |p: usize| {
                let pair = _mm256_loadu2_m128i(
                    src.add(usize::from(b.from[p + 4])).cast(),
                    src.add(usize::from(b.from[p])).cast(),
                );
                let weights = _mm256_loadu_si256(b.weights[p].as_ptr().cast());
                _mm256_maddubs_epi16(weights, _mm256_shuffle_epi8(pair, mask))
            };
            // The wrapping add restores the unsigned offset and rounds in Q8.
            let combine = |a, b| {
                _mm256_srli_epi16::<8>(_mm256_add_epi16(
                    _mm256_hadd_epi16(a, b),
                    _mm256_set1_epi16(i16::MIN + 128),
                ))
            };
            let pixels = _mm256_packus_epi16(combine(mix(0), mix(1)), combine(mix(2), mix(3)));
            _mm256_storeu_si256(dst.add(b.dst).cast(), pixels);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(s: &[u8], spec: (usize, usize, usize, usize), x: usize, y: usize) -> [u8; 4] {
        let (w, h, dw, dh) = spec;
        let mut channels = [0; 4];
        let (l, t) = (x * w, y * h);
        for i in t / dh..(t + h).div_ceil(dh) {
            let sy = (t + h).min((i + 1) * dh) - t.max(i * dh);
            for j in l / dw..(l + w).div_ceil(dw) {
                let sx = (l + w).min((j + 1) * dw) - l.max(j * dw);
                for c in 0..4 {
                    channels[c] += usize::from(s[(i * w + j) * 4 + c]) * sx * sy;
                }
            }
        }
        channels.map(|v| ((v + w * h / 2) / (w * h)) as u8)
    }
    #[test]
    fn arbitrary_edges_and_channel_order() {
        if !is_x86_feature_detected!("avx2") {
            return;
        }
        for spec @ (w, h, dw, dh) in [
            (24, 27, 8, 9),
            (19, 17, 9, 8),
            (101, 57, 60, 34),
            (124, 77, 93, 58),
            (79, 43, 69, 36),
        ] {
            let s: Vec<_> = (0..w * h * 4)
                .map(|i| ((i * 109) ^ (i / 23)) as u8)
                .collect();
            let mut out = vec![17; dw * dh * 4 + 2];
            let mut filter = Plan::new(w, h, dw, dh).unwrap();
            assert!(filter.resize(&s, &mut out[1..1 + dw * dh * 4]));
            assert_eq!(filter.render(&s).unwrap(), out[1..1 + dw * dh * 4]);
            assert_eq!(out[0], 17);
            assert_eq!(out[1 + dw * dh * 4], 17);
            for y in 0..dh {
                for x in 0..dw {
                    let start = 1 + (y * dw + x) * 4;
                    for (pixel, reference) in
                        out[start..start + 4].iter().zip(exact(&s, spec, x, y))
                    {
                        assert!(pixel.abs_diff(reference) <= 2, "{spec:?} {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_unusable_scales_and_partial_buffers() {
        for (w, h, dw, dh) in [
            (0, 0, 0, 0),
            (16, 16, usize::MAX, 12),
            (16, 16, 16, 16),
            (24, 26, 8, 8),
            (4128, 2160, 2048, 1080),
        ] {
            assert!(Plan::new(w, h, dw, dh).is_none());
        }
        if let Some(mut q) = Plan::new(16, 16, 8, 8) {
            let mut out = [0; 8 * 8 * 4];
            assert!(!q.resize(&[5; 16 * 16 * 4 - 1], &mut out));
            assert!(!q.resize(&[5; 16 * 16 * 4], &mut out[..8 * 8 * 4 - 1]));
            assert_eq!(out, [0; 8 * 8 * 4]);
            for color in [0, 1, 127, 128, 254, 255] {
                assert!(q.resize(&[color; 16 * 16 * 4], &mut out));
                assert_eq!(out, [color; 8 * 8 * 4]);
            }
        }
    }
}
