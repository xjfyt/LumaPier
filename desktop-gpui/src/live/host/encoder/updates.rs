//! One confirmed reference per session. Every patch is independent of
//! previous patches, so the transport may always discard a stale packet.
use super::*;

struct Reference {
    id: u32,
    pixels: Arc<RgbImage>,
    source: (u32, u32),
    quality: u8,
    created: Instant,
}

#[derive(Default)]
pub(super) struct Sender {
    budget: Budget,
    reference: Option<Reference>,
    next_id: u32,
    issued: Option<Instant>,
}

impl Sender {
    pub(super) fn next(
        &mut self,
        sid: &str,
        pixels: Arc<RgbImage>,
        quality: u8,
        source: Option<(u32, u32)>,
        flow: &Flow,
        now: Instant,
    ) -> Result<Vec<u8>, String> {
        let Some(size) = source.filter(|_| flow.regions) else {
            return self.budget.encode(sid, &pixels, quality, source);
        };
        if let Some(base) = &self.reference
            && base.source == size
            && base.quality == quality
            && base.id == flow.ack.load(Ordering::Acquire)
            && now.saturating_duration_since(base.created) < Duration::from_secs(8)
            && let Some((x, y, crop)) = regions::crop(&base.pixels, &pixels)
        {
            let mut bytes = Vec::with_capacity(4096);
            bytes.extend_from_slice(sid.as_bytes());
            bytes.extend_from_slice(b"LPR1");
            bytes.extend_from_slice(&base.id.to_be_bytes());
            for n in [x, y, crop.width() as u16, crop.height() as u16] {
                bytes.extend_from_slice(&n.to_be_bytes());
            }
            encode(&mut bytes, &crop, quality, None, None)?;
            if bytes.len() <= MAX_JPEG + sid.len() {
                return Ok(bytes);
            }
        }
        // While waiting for an ACK, send ordinary self-contained pictures.
        // Periodically renew the reference in case the key or ACK was lost.
        let renew = self
            .issued
            .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(400));
        if renew {
            self.next_id = self.next_id.wrapping_add(1).max(1);
            self.budget.key = Some(self.next_id);
            self.issued = Some(now);
        }
        let packet = self.budget.encode(sid, &pixels, quality, source)?;
        if renew {
            self.reference = None;
            // Never reference the original RGB image after a budget resize.
            if self.budget.fallback.is_none() {
                self.reference = Some(Reference {
                    id: self.next_id,
                    pixels,
                    source: size,
                    quality,
                    created: now,
                });
            }
        }
        Ok(packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn office_pointer_updates_wait_for_ack_and_ignore_dropped_patches() {
        let mut tx = Sender::default();
        let mut rx = crate::live::transport::regions::Decoder::default();
        let sid = "00000000-0000-0000-0000-000000000001";
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let start = Instant::now();
        let canvas = Arc::new(RgbImage::from_fn(1280, 720, |x, y| {
            if y % 32 < 2 || (x % 12 < 5 && y % 32 < 16 && x % 250 < 120) {
                image::Rgb([34, 45, 66])
            } else {
                image::Rgb([233, 242, 249])
            }
        }));
        let mut frame = |pixels, ms| {
            tx.next(
                sid,
                pixels,
                72,
                Some((1920, 1080)),
                &flow,
                start + Duration::from_millis(ms),
            )
            .unwrap()
        };
        let key = frame(canvas.clone(), 0);
        let (_, source, ack) = rx.decode(&key[36..], true, false).unwrap().unwrap();
        assert_eq!(source, Some((1920, 1080)));
        let waiting = frame(canvas.clone(), 33);
        assert!(waiting[36..].starts_with(&[255, 216]));
        assert!(
            rx.decode(&waiting[36..], true, false)
                .unwrap()
                .unwrap()
                .2
                .is_none()
        );
        flow.ack.store(ack.unwrap(), Ordering::Release);
        let mut total = 0;
        for i in 1..=12 {
            let mut moved = canvas.clone();
            for x in 40 * i..40 * i + 16 {
                for y in 100..120 {
                    Arc::make_mut(&mut moved).put_pixel(x, y, image::Rgb([0, 0, 0]));
                }
            }
            let patch = frame(moved, i as u64 * 33 + 33);
            total += patch.len();
            assert_eq!(&patch[36..40], b"LPR1");
            if i % 4 == 0 {
                let (result, source, ack) = rx.decode(&patch[36..], true, false).unwrap().unwrap();
                assert_eq!(result.size(0).width.0, 1280);
                assert_eq!(source, Some((1920, 1080)));
                assert_eq!(ack, None);
            }
        }
        println!(
            "720p pointer, 12 frames: full={} regions={total} first={}",
            key.len() * 12,
            key.len()
        );
        assert!(total < key.len());
        let next = frame(canvas.clone(), 9000);
        assert_ne!(crate::live::dimensions::base(&next[36..]), ack);
        assert!(frame(canvas, 9033)[36..].starts_with(&[255, 216]));
    }
}
