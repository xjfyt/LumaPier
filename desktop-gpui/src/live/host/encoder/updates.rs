//! One confirmed reference per session. Every patch is independent of
//! previous patches, so the transport may always discard a stale packet.
use super::*;

const RENEW: Duration = Duration::from_millis(400);

struct Reference {
    id: u32,
    pixels: Arc<RgbImage>,
    source: (u32, u32),
    quality: u8,
    created: Instant,
    key_size: usize,
    scroll_bytes: usize,
    fast_ack: bool,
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
        let ack = flow.ack.load(Ordering::Acquire);
        if let Some(base) = &mut self.reference {
            // On a slow link an extra key can cost several full frames
            // waiting for its ACK. Only rebase proactively if the previous
            // key was confirmed before the very next picture.
            base.fast_ack &= base.id == ack;
        }
        if let Some(base) = &mut self.reference
            && base.source == size
            && base.quality == quality
            && base.id == ack
            && now.saturating_duration_since(base.created) < Duration::from_secs(8)
            && let Some(update) = regions::plan(&base.pixels, &pixels, flow.atlas)
            // A scrolling viewport exposes an ever larger strip relative
            // to a fixed base. Amortize a new key against repeated strips.
            && !(base.fast_ack
                && base.scroll_bytes >= base.key_size * 2
                && now.saturating_duration_since(base.created) >= RENEW
                && matches!(update, regions::Update::Scroll(..)))
        {
            let mut bytes = Vec::with_capacity(4096);
            bytes.extend_from_slice(sid.as_bytes());
            let copy = if let regions::Update::Scroll(area, ..) = &update {
                Some(*area)
            } else {
                None
            };
            let jpeg = match update {
                regions::Update::Single(x, y, crop) => {
                    bytes.extend_from_slice(b"LPR1");
                    bytes.extend_from_slice(&base.id.to_be_bytes());
                    for n in [x, y, crop.width() as u16, crop.height() as u16] {
                        bytes.extend_from_slice(&n.to_be_bytes());
                    }
                    crop
                }
                regions::Update::Atlas(rectangles, atlas)
                | regions::Update::Scroll(_, rectangles, atlas) => {
                    bytes.extend_from_slice(if copy.is_some() { b"LPS1" } else { b"LPA1" });
                    bytes.extend_from_slice(&base.id.to_be_bytes());
                    if let Some(area) = copy {
                        for n in area {
                            bytes.extend_from_slice(&n.to_be_bytes());
                        }
                    }
                    bytes.extend_from_slice(&(atlas.width() as u16).to_be_bytes());
                    bytes.extend_from_slice(&(atlas.height() as u16).to_be_bytes());
                    bytes.push(rectangles.len() as u8);
                    for n in rectangles.iter().flatten() {
                        bytes.extend_from_slice(&n.to_be_bytes());
                    }
                    atlas
                }
            };
            encode(&mut bytes, &jpeg, quality, None, None)?;
            if bytes.len() <= MAX_JPEG + sid.len() {
                base.scroll_bytes = if copy.is_some() {
                    base.scroll_bytes.saturating_add(bytes.len())
                } else {
                    0
                };
                return Ok(bytes);
            }
        }
        // While waiting for an ACK, send ordinary self-contained pictures.
        // Periodically renew the reference in case the key or ACK was lost.
        let renew = self
            .issued
            .is_none_or(|last| now.saturating_duration_since(last) >= RENEW);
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
                *flow.idle_base.lock().unwrap_or_else(|e| e.into_inner()) =
                    (self.next_id, Arc::downgrade(&pixels));
                self.reference = Some(Reference {
                    id: self.next_id,
                    pixels,
                    source: size,
                    quality,
                    created: now,
                    key_size: packet.len(),
                    scroll_bytes: 0,
                    fast_ack: true,
                });
            }
        }
        Ok(packet)
    }
}

#[cfg(all(test, not(debug_assertions)))]
mod motion_test;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_acknowledged_unchanged_snapshot_defers_periodic_repair() {
        let mut tx = Sender::default();
        let mut rx = crate::live::transport::regions::Decoder::default();
        let flow = Flow {
            regions: true,
            atlas: true,
            ..Default::default()
        };
        let sid = "00000000-0000-0000-0000-000000000001";
        let now = Instant::now();
        let page = Arc::new(RgbImage::new(1280, 720));
        let key = tx
            .next(sid, page.clone(), 72, Some((1280, 720)), &flow, now)
            .unwrap();
        let (_, _, ack) = rx.decode(&key[36..], true, true).unwrap().unwrap();
        let due = |secs, frame| flow.repair_due(Duration::from_secs(secs), Some(frame));
        assert!(due(4, &page));
        flow.ack.store(ack.unwrap(), Ordering::Release);
        assert!(!due(4, &page) && !due(44, &page) && due(45, &page));
        let mut cursor = page.clone();
        Arc::make_mut(&mut cursor).put_pixel(42, 42, image::Rgb([255; 3]));
        assert!(due(4, &cursor));
        let update = tx
            .next(
                sid,
                cursor.clone(),
                72,
                Some((1280, 720)),
                &flow,
                now + Duration::from_millis(60),
            )
            .unwrap();
        assert_eq!(&update[36..40], b"LPR1");
        assert!(due(4, &cursor));
        let next = tx
            .next(
                sid,
                cursor.clone(),
                72,
                Some((1280, 720)),
                &flow,
                now + Duration::from_secs(9),
            )
            .unwrap();
        let (_, _, ack) = rx.decode(&next[36..], true, true).unwrap().unwrap();
        assert!(due(4, &cursor));
        flow.ack.store(ack.unwrap(), Ordering::Release);
        assert!(!due(4, &cursor));
        assert!(due(4, &page));
    }

    #[test]
    fn scrolling_reuses_confirmed_pixels_and_replaces_cursor_and_exposed_strip() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let mut tx = Sender::default();
        let mut rx = crate::live::transport::regions::Decoder::default();
        let mut flow = Flow {
            regions: true,
            atlas: true,
            ..Default::default()
        };
        let start = Instant::now();
        let mut send = |offset: i32, ms, flow: &Flow| {
            let pixels = RgbImage::from_fn(1280, 720, |x, y| {
                let mut v = 212;
                if (80..1200).contains(&x) && (48..688).contains(&y) {
                    // Grayscale document rows interspersed with text.
                    let y = (y as i32 + offset + 128) as u32;
                    v = if x % 12 < 6 && y % 24 < 14 { 35 } else { 225 };
                    v += (y / 4 * 7 + x / 32 * 13 + y / 16 * x / 48) % 27;
                }
                if (896..912).contains(&x) && (272..288).contains(&y) {
                    v = 0;
                }
                image::Rgb([v as u8; 3])
            });
            tx.next(
                sid,
                Arc::new(pixels),
                72,
                Some((1280, 720)),
                flow,
                start + Duration::from_millis(ms),
            )
            .unwrap()
        };
        let key = send(0, 0, &flow);
        let (_, _, ack) = rx.decode(&key[36..], true, true).unwrap().unwrap();
        flow.ack.store(ack.unwrap(), Ordering::Release);
        for (i, offset) in [32, -64].into_iter().enumerate() {
            flow.atlas = true;
            let scroll = send(offset, i as u64 * 80 + 25, &flow);
            assert_eq!(&scroll[36..40], b"LPS1");
            let (frame, _, _) = rx.decode(&scroll[36..], true, true).unwrap().unwrap();
            flow.atlas = false;
            let full = send(offset, i as u64 * 80 + 50, &flow);
            let (expected, _, _) = rx.decode(&full[36..], true, false).unwrap().unwrap();
            assert!(frame.as_bytes(0) == expected.as_bytes(0));
            println!(
                "720p scroll {offset}px: full={} scroll={}",
                full.len(),
                scroll.len()
            );
            assert!(scroll.len() * 3 < full.len());
        }
    }

    #[test]
    fn distant_pointer_updates_match_a_full_frame_after_a_dropped_atlas() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let mut tx = Sender::default();
        let mut rx = crate::live::transport::regions::Decoder::default();
        let mut flow = Flow {
            regions: true,
            atlas: true,
            ..Default::default()
        };
        let start = Instant::now();
        let source = Some((1280, 720));
        let mut send = |x, y, ms, flow: &Flow| {
            // Grayscale, MCU-aligned changes allow byte-exact comparison
            // against a full JPEG without chroma interpolation at seams.
            let pixels = RgbImage::from_fn(1280, 720, |u, v| {
                let gray = if (x..x + 16).contains(&u) && (y..y + 32).contains(&v) {
                    0
                } else if u % 12 < 5 && v % 32 < 16 {
                    96
                } else {
                    240
                };
                image::Rgb([gray; 3])
            });
            tx.next(
                sid,
                Arc::new(pixels),
                72,
                source,
                flow,
                start + Duration::from_millis(ms),
            )
            .unwrap()
        };
        let key = send(16, 16, 0, &flow);
        let (base, _, ack) = rx.decode(&key[36..], true, true).unwrap().unwrap();
        flow.ack.store(ack.unwrap(), Ordering::Release);
        let first = send(1120, 608, 33, &flow);
        let (prior, _, _) = rx.decode(&first[36..], true, true).unwrap().unwrap();
        let lost = send(1152, 640, 66, &flow);
        let latest = send(1232, 672, 99, &flow);
        for packet in [&first, &lost, &latest] {
            assert_eq!(&packet[36..40], b"LPA1");
            assert_eq!(packet[36 + 12], 2);
        }
        let (result, actual, ack) = rx.decode(&latest[36..], true, true).unwrap().unwrap();
        assert_eq!(actual, source);
        assert_eq!(ack, None);
        assert!(result.as_bytes(0) != base.as_bytes(0));
        assert!(result.as_bytes(0) != prior.as_bytes(0));

        // A peer supporting only single rectangles must receive an ordinary
        // JPEG here: the bounding box covers more than 2/3 of the screen.
        flow.atlas = false;
        let full = send(1232, 672, 132, &flow);
        assert!(full[36..].starts_with(&[0xff, 0xd8]));
        let (expected, _, _) = rx.decode(&full[36..], true, false).unwrap().unwrap();
        assert!(result.as_bytes(0).unwrap() == expected.as_bytes(0).unwrap());
        println!(
            "720p distant pointer, including session ID: full={} atlas={} key={}",
            full.len(),
            latest.len(),
            key.len()
        );
        assert!(latest.len() * 4 < full.len());
    }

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
