//! One confirmed reference per session. Every patch is independent of
//! previous patches, so the transport may always discard a stale packet.
use super::*;

const RENEW: Duration = Duration::from_millis(400);
const REBASE: Duration = Duration::from_secs(8);

struct Reference {
    id: u32,
    pixels: Arc<RgbImage>,
    source: (u32, u32),
    quality: u8,
    created: Instant,
    key_size: usize,
    scroll_bytes: usize,
    fast_ack: bool,
    needs_detail: bool,
}

#[derive(Default)]
pub(super) struct Sender {
    budget: Budget,
    reference: Option<Reference>,
    next_id: u32,
    issued: Option<Instant>,
    last_jpeg: Option<Instant>,
    retained_detail: bool,
    last_tiny: Vec<u8>,
}

impl Sender {
    pub(super) fn preserved_detail(&self, still: bool, target: u8) -> bool {
        (still || self.retained_detail)
            && self.budget.penalty == 0
            && self.budget.fallback.is_none()
            && self
                .reference
                .as_ref()
                .is_some_and(|base| base.quality == target && !base.needs_detail)
    }

    pub(super) fn next(
        &mut self,
        sid: &str,
        pixels: Arc<RgbImage>,
        quality: u8,
        source: Option<(u32, u32)>,
        flow: &Flow,
        now: Instant,
    ) -> Result<Vec<u8>, String> {
        // Keep continuous large updates on 4:2:0. Retain full color on
        // the first screen, after a pause, and for small text edits.
        self.retained_detail = false;
        let mut last_tiny = std::mem::take(&mut self.last_tiny);
        let last = self.last_jpeg.replace(now);
        let interval = last.map(|at| now.saturating_duration_since(at));
        let quiet = interval.is_none_or(|gap| gap >= RENEW);
        // Encoder timestamps may be closer than the four-second capture
        // repair timer. Require two distinct tiny edits before extending.
        let spaced = !last_tiny.is_empty()
            && interval.is_some_and(|gap| {
                (Duration::from_secs(1)..=Duration::from_millis(3900)).contains(&gap)
            });
        let detail = quality >= DETAIL_QUALITY
            && (quiet || self.budget.previous != Some((pixels.dimensions(), quality)));
        let Some(size) = source.filter(|_| flow.regions) else {
            return self.budget.encode(sid, &pixels, quality, source, detail);
        };
        let ack = flow.ack.load(Ordering::Acquire);
        let mut full_detail = detail;
        if let Some(base) = &mut self.reference {
            // On a slow link an extra key can cost several full frames
            // waiting for its ACK. Only rebase proactively if the previous
            // key was confirmed before the very next picture.
            base.fast_ack &= base.id == ack;
        }
        if let Some(base) = &mut self.reference
            && base.source == size
            && !(base.needs_detail && detail)
            && base.id == ack
            // A blinking caret can prevent idle expiry indefinitely.
            // Keep tiny edits on an acknowledged full-quality reference.
            && (base.quality == quality
                || (quiet
                    && !base.needs_detail
                    && self.budget.penalty == 0
                    && base.quality > quality
                    && flow
                        .rate
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .allow_sharp_patch(base.quality)))
            && (now.saturating_duration_since(base.created) < REBASE
                || (!base.needs_detail
                    && now.saturating_duration_since(base.created) < Duration::from_secs(45)
                    && (last == Some(base.created)
                        || (spaced && base.quality == quality)
                        || interval.is_some_and(|gap| gap < Duration::from_secs(1)))))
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
            let small_edit = copy.is_none() && jpeg.width() * jpeg.height() <= 256 * 256;
            // Permit the first tiny edit after an acknowledged still (a
            // pointer move before a click) and frequent edits like a caret.
            // A later pause still allows a full repair of the final patch.
            let old = now.saturating_duration_since(base.created) >= REBASE;
            let tiny_only = base.quality != quality || old;
            if !tiny_only || small_edit {
                encode(
                    &mut bytes,
                    &jpeg,
                    base.quality,
                    None,
                    None,
                    (detail || small_edit).then_some(MAX_JPEG + sid.len()),
                )?;
                let tiny = small_edit && bytes.len() <= 8192.min(base.key_size / 8);
                if bytes.len() <= MAX_JPEG + sid.len()
                    && (!tiny_only || tiny)
                    && !(old && spaced && bytes == last_tiny)
                {
                    if tiny
                        && interval.is_some_and(|gap| gap >= Duration::from_secs(1))
                        && base.quality == quality
                        && !base.needs_detail
                        && self.budget.penalty == 0
                        && self.budget.fallback.is_none()
                    {
                        last_tiny.clone_from(&bytes);
                        self.last_tiny = last_tiny;
                    }
                    base.scroll_bytes = if copy.is_some() {
                        base.scroll_bytes.saturating_add(bytes.len())
                    } else {
                        0
                    };
                    self.retained_detail = base.quality != quality;
                    return Ok(bytes);
                }
                // An oversized patch already exceeded the 4:2:0 limit.
                full_detail &= bytes.len() <= MAX_JPEG + sid.len();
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
        let packet = self
            .budget
            .encode(sid, &pixels, quality, source, full_detail)?;
        if renew {
            self.reference = None;
            // Never reference the original RGB image after a budget resize.
            if self.budget.fallback.is_none() {
                let needs_detail = quality >= DETAIL_QUALITY && !detail;
                // A motion key still needs one full-color refresh on idle.
                if !needs_detail {
                    *flow.idle_base.lock().unwrap_or_else(|e| e.into_inner()) =
                        (self.next_id, Arc::downgrade(&pixels));
                }
                self.reference = Some(Reference {
                    id: self.next_id,
                    pixels,
                    source: size,
                    quality,
                    created: now,
                    key_size: packet.len(),
                    scroll_bytes: 0,
                    fast_ack: true,
                    needs_detail,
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
    fn blinking_caret_keeps_the_confirmed_still_sharp_after_motion() {
        let p = Profile::default();
        let mut tx = Sender::default();
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let sid = "00000000-0000-0000-0000-000000000001";
        let page = Arc::new(RgbImage::from_fn(512, 256, |x, y| {
            image::Rgb([((x ^ y) * 23) as u8; 3])
        }));
        let mut changed = page.clone();
        Arc::make_mut(&mut changed).put_pixel(30, 30, image::Rgb([255; 3]));
        let size = Some(page.dimensions());
        let mut now = Instant::now();
        let ms = Duration::from_millis;
        {
            let mut rate = flow.rate.lock().unwrap();
            for _ in 0..7 {
                assert!(rate.plan(p, now, false).0.is_zero());
                rate.sent(144_000, now);
                now += ms(210);
            }
            rate.video_sent(9000, now);
        }
        now += ms(500);
        let key = tx.next(sid, page.clone(), 72, size, &flow, now).unwrap();
        assert!(tx.preserved_detail(true, p.quality));
        flow.ack.store(tx.next_id, Ordering::Release);
        {
            let mut rate = flow.rate.lock().unwrap();
            rate.sent(key.len(), now);
            rate.sharp_still(p);
            assert!(!rate.outstanding(now).is_zero());
        }
        for i in 0..55 {
            now += ms(530);
            let (wait, quality, repair) = flow.rate.lock().unwrap().plan(p, now, false);
            assert_eq!((wait, repair), (ms(0), false));
            assert!(quality < p.quality);
            let pixels = if i % 2 == 0 { &changed } else { &page };
            let patch = tx
                .next(sid, pixels.clone(), quality, size, &flow, now)
                .unwrap();
            assert_eq!(&patch[36..40], b"LPR1");
            assert!(tx.preserved_detail(false, p.quality) && patch.len() < 8192);
            let mut rate = flow.rate.lock().unwrap();
            rate.sent(patch.len(), now);
            rate.sharp_still(p);
        }
        let mut rate = flow.rate.lock().unwrap();
        assert_eq!(rate.plan(p, now + ms(1200), false), (ms(0), 72, false));
    }

    #[test]
    fn only_quiet_tiny_edits_may_ignore_a_lower_automatic_quality() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let page = Arc::new(RgbImage::from_fn(512, 256, |x, y| {
            image::Rgb([((x ^ y) * 23) as u8; 3])
        }));
        let size = Some(page.dimensions());
        for case in 0..7 {
            let mut tx = Sender::default();
            let flow = Flow {
                regions: true,
                ..Default::default()
            };
            let p = Profile {
                auto: case != 0,
                mbps: if case == 1 { 3 } else { 0 },
                ..Profile::default()
            };
            let now = Instant::now();
            flow.rate.lock().unwrap().plan(p, now, case == 5);
            tx.next(sid, page.clone(), 72, size, &flow, now).unwrap();
            if case != 2 {
                flow.ack.store(tx.next_id, Ordering::Release);
            }
            let mut next = page.clone();
            if case == 3 {
                next = Arc::new(RgbImage::new(512, 256));
            }
            if case == 6 {
                tx.budget.penalty = 12;
                assert!(!tx.preserved_detail(true, p.quality));
            }
            let delay = Duration::from_millis(if case == 4 { 300 } else { 530 });
            let packet = tx.next(sid, next, 56, size, &flow, now + delay).unwrap();
            assert_eq!(&packet[36..38], &[0xff, 0xd8]);
            assert!(!tx.preserved_detail(false, p.quality));
        }
    }

    #[test]
    fn spaced_edits_keep_a_confirmed_base_until_the_final_repair() {
        let mut tx = Sender::default();
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let sid = "00000000-0000-0000-0000-000000000001";
        let start = Instant::now();
        let ms = Duration::from_millis;
        let page = RgbImage::from_fn(512, 256, |x, y| image::Rgb([((x ^ y) * 23) as u8; 3]));
        let size = Some(page.dimensions());
        tx.next(sid, Arc::new(page.clone()), 85, size, &flow, start)
            .unwrap();
        flow.ack.store(tx.next_id, Ordering::Release);
        let mut last = Arc::new(page.clone());
        // J11: offsets on the sender, measured from encoding the full key.
        for (i, age) in [6078, 9389, 13007, 16319, 19279].into_iter().enumerate() {
            last = Arc::new(page.clone());
            if i % 2 == 0 {
                Arc::make_mut(&mut last).put_pixel(30, 30, image::Rgb([255; 3]));
            }
            let packet = tx
                .next(sid, last.clone(), 85, size, &flow, start + ms(age))
                .unwrap();
            assert_eq!(&packet[36..40], b"LPR1");
            assert!(packet.len() <= 8192);
        }
        assert!(flow.repair_due(ms(4000), Some(&last)));
        let key = tx
            .next(sid, last.clone(), 85, size, &flow, start + ms(23279))
            .unwrap();
        let id = crate::live::dimensions::base(&key[36..]).unwrap();
        assert_ne!(id, flow.ack.load(Ordering::Acquire));
        flow.ack.store(id, Ordering::Release);
        assert!(!flow.repair_due(ms(44999), Some(&last)));
        assert!(flow.repair_due(ms(45000), Some(&last)));
    }

    #[test]
    fn spaced_edits_require_two_distinct_tiny_patches_and_a_current_ack() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let start = Instant::now();
        let ms = Duration::from_millis;
        let page = Arc::new(RgbImage::from_fn(512, 256, |x, y| {
            image::Rgb([((x ^ y) * 23) as u8; 3])
        }));
        let size = Some(page.dimensions());
        let mut edit = page.clone();
        Arc::make_mut(&mut edit).put_pixel(30, 30, image::Rgb([255; 3]));
        let mut large = (*page).clone();
        for y in 0..240 {
            for x in 0..240 {
                large.put_pixel(x, y, image::Rgb([((x * y) ^ (x + y)) as u8; 3]));
            }
        }
        let large = Arc::new(large);
        for (case, gap) in [1000, 3900, 3901, 3899, 3100, 3100, 3100, 3100, 3100]
            .into_iter()
            .enumerate()
        {
            let mut tx = Sender::default();
            let flow = Flow {
                regions: true,
                ..Default::default()
            };
            tx.next(sid, page.clone(), 85, size, &flow, start).unwrap();
            flow.ack.store(tx.next_id, Ordering::Release);
            let at = if case == 8 { 41900 } else { 7000 };
            let prior = if case == 7 {
                large.clone()
            } else {
                edit.clone()
            };
            let first = tx
                .next(sid, prior, 85, size, &flow, start + ms(at))
                .unwrap();
            assert_eq!(&first[36..40], b"LPR1");
            assert_eq!(first.len() > 8192, case == 7);
            if case == 4 {
                flow.ack.store(0, Ordering::Release);
            }
            let pixels = match case {
                3 => edit.clone(),
                5 => large.clone(),
                _ => page.clone(),
            };
            let quality = if case == 6 { 72 } else { 85 };
            let packet = tx
                .next(sid, pixels, quality, size, &flow, start + ms(at + gap))
                .unwrap();
            assert_eq!(&packet[36..40] == b"LPR1", case < 2);
        }
    }

    #[test]
    fn small_frequent_edits_keep_the_confirmed_base_but_not_forever() {
        let mut tx = Sender::default();
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let sid = "00000000-0000-0000-0000-000000000001";
        let start = Instant::now();
        let page = Arc::new(RgbImage::from_fn(512, 256, |x, y| {
            image::Rgb([((x ^ y) * 23) as u8; 3])
        }));
        let mut changed = page.clone();
        Arc::make_mut(&mut changed).put_pixel(30, 30, image::Rgb([255; 3]));
        let size = Some(page.dimensions());
        let first = tx.next(sid, page, 85, size, &flow, start).unwrap();
        assert!(first.len() > 8 * 1024);
        flow.ack.store(tx.next_id, Ordering::Release);
        for ms in [12_500, 13_030, 44_900, 45_000] {
            let now = start + Duration::from_millis(ms);
            if ms == 44_900 {
                tx.last_jpeg = Some(now - Duration::from_millis(530));
            }
            let frame = tx.next(sid, changed.clone(), 85, size, &flow, now).unwrap();
            assert_eq!(&frame[36..40] == b"LPR1", ms < 45_000);
        }
    }

    #[test]
    fn high_quality_desktop_and_patch_keep_one_pixel_color_strokes() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let mut tx = Sender::default();
        let mut rx = crate::live::transport::regions::Decoder::default();
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let mut page = RgbImage::from_pixel(320, 120, image::Rgb([248; 3]));
        let start = Instant::now();
        for (x, ms) in [(34, 0), (98, 40)] {
            for y in 33..47 {
                page.put_pixel(x, y, image::Rgb([18, 64, 224]));
            }
            let packet = tx
                .next(
                    sid,
                    Arc::new(page.clone()),
                    85,
                    Some(page.dimensions()),
                    &flow,
                    start + Duration::from_millis(ms),
                )
                .unwrap();
            assert_eq!(packet[36..].starts_with(b"LPR1"), x == 98);
            let (frame, _, ack) = rx.decode(&packet[36..], true, false).unwrap().unwrap();
            if let Some(id) = ack {
                flow.ack.store(id, Ordering::Release);
            }
            let bgra = frame.as_bytes(0).unwrap();
            let index = ((40 * page.width() + x) * 4) as usize;
            assert!(
                bgra[index] >= 200,
                "blue on the thin stroke: {}",
                bgra[index]
            );
            assert!(
                bgra[index + 6] >= 230,
                "red on adjacent paper: {}",
                bgra[index + 6]
            );
        }
    }

    #[test]
    fn acknowledged_motion_key_gets_one_sharp_refresh_when_activity_stops() {
        let mut tx = Sender::default();
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let sid = "00000000-0000-0000-0000-000000000001";
        let mut page = RgbImage::from_pixel(320, 120, image::Rgb([248; 3]));
        for y in 33..47 {
            page.put_pixel(34, y, image::Rgb([18, 64, 224]));
        }
        let page = Arc::new(page);
        let start = Instant::now();
        // Keep sending whole pictures while a previous key is unconfirmed.
        let mut packet = |ms| {
            tx.next(
                sid,
                page.clone(),
                85,
                Some(page.dimensions()),
                &flow,
                start + Duration::from_millis(ms),
            )
            .unwrap()
        };
        let first = packet(0);
        packet(200);
        let moving = packet(400);
        let ack = |bytes: &[u8]| {
            let id = crate::live::dimensions::base(&bytes[36..]).unwrap();
            flow.ack.store(id, Ordering::Release);
        };
        ack(&moving);
        assert!(flow.repair_due(Duration::from_secs(4), Some(&page)));
        let still = packet(4400);
        ack(&still);
        assert!(!flow.repair_due(Duration::from_secs(4), Some(&page)));
        let decode = |bytes: &[u8]| image::load_from_memory(&bytes[36..]).unwrap().into_rgb8();
        assert!(decode(&moving) != decode(&still));
        assert!(decode(&still) == decode(&first));
    }

    #[test]
    fn withheld_fallback_cannot_confirm_a_reference_or_delay_idle_repair() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let start = Instant::now();
        let size = (640, 480);
        let mut tx = Sender::default();
        let flow = Flow {
            regions: true,
            ..Default::default()
        };
        let mut send = |page: &Arc<RgbImage>, ms| {
            tx.next(
                sid,
                page.clone(),
                72,
                Some(size),
                &flow,
                start + Duration::from_millis(ms),
            )
            .unwrap()
        };
        let first = Arc::new(RgbImage::new(size.0, size.1));
        let id = |bytes: &[u8]| crate::live::dimensions::base(&bytes[sid.len()..]);
        flow.ack
            .store(id(&send(&first, 0)).unwrap(), Ordering::Release);
        assert!(!flow.repair_due(Duration::from_secs(4), Some(&first)));

        // Prepared by updates.next, then withheld by the video worker.
        let second = Arc::new(RgbImage::from_pixel(size.0, size.1, image::Rgb([210; 3])));
        let withheld = id(&send(&second, 500)).unwrap();
        assert!(flow.repair_due(Duration::from_secs(4), Some(&second)));
        let mut last = second.clone();
        Arc::make_mut(&mut last).put_pixel(5, 5, image::Rgb([1, 2, 3]));
        let plain = send(&last, 899);
        assert!(plain[sid.len()..].starts_with(&[0xff, 0xd8]));
        assert_eq!(id(&plain), None);
        assert!(flow.repair_due(Duration::from_secs(4), Some(&last)));
        let sent = id(&send(&last, 900)).unwrap();
        assert_ne!(sent, withheld);
        assert!(flow.repair_due(Duration::from_secs(4), Some(&last)));
        flow.ack.store(sent, Ordering::Release);
        assert!(!flow.repair_due(Duration::from_secs(4), Some(&last)));
        assert!(send(&last, 950)[sid.len()..].starts_with(b"LPR1"));
    }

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
