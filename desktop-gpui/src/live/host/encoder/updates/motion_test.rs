//! Comparable geometry to tools/mf-probe, using the actual RGB sender.
//! The first test simulates one- and four-frame ACKs. The optional tests
//! below also exercise actual decoding and wall-clock pacing.
use super::*;

#[test]
fn rolling_desktop_payload_at_1080p60() {
    let baseline = run(true, 1);
    let adaptive = run(false, 1);
    assert!(adaptive * 10 < baseline * 9);
    // Acknowledgements taking four frames must not cause extra key frames.
    assert_eq!(run(true, 4), run(false, 4));
}

fn run(fixed_base: bool, delay: u32) -> usize {
    let sid = "00000000-0000-0000-0000-000000000001";
    let flow = Flow {
        regions: true,
        atlas: true,
        ..Default::default()
    };
    let mut sender = Sender::default();
    let mut pending = None;
    let (w, h) = (1920u32, 1080u32);
    let page = document(w, h);
    let start = Instant::now();
    let mut bytes = 0;
    let mut scrolls = 0;
    let mut full = 0;
    let mut times = Vec::new();
    for i in 0..180 {
        let frame = scroll(&page, i);
        if let Some((at, id)) = pending
            && i == at
        {
            flow.ack.store(id, Ordering::Release);
            pending = None;
        }
        if fixed_base && let Some(base) = &mut sender.reference {
            base.fast_ack = false;
        }
        let tick = Instant::now();
        let packet = sender
            .next(
                sid,
                Arc::new(frame),
                72,
                Some((w, h)),
                &flow,
                start + Duration::from_secs_f64(i as f64 / 60.),
            )
            .unwrap();
        times.push(tick.elapsed().as_micros());
        let data = &packet[sid.len()..];
        if let Some(id) = crate::live::dimensions::base(data) {
            pending = Some((i + delay, id));
        }
        scrolls += usize::from(data.starts_with(b"LPS1"));
        full += usize::from(data.starts_with(&[0xff, 0xd8]));
        bytes += data.len();
    }
    times.sort_unstable();
    println!(
        "1080p60 synthetic, 180 pictures, fixed={fixed_base}, ACK={delay}: {bytes} B, {:.3} Mbps, {scrolls} scrolls, {full} full, p95 {} us",
        bytes as f64 * 8. / 3e6,
        times[170]
    );
    assert!(scrolls > 90);
    bytes
}

fn document(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let glyph = (x / 15 + y / 31 * 997).wrapping_mul(0x9e3779b9);
        let ink = x % 15 < 12
            && y % 31 < 20
            && x % 660 < 600
            && ((glyph >> ((x % 15 + y % 31) % 32)) & 1) != 0;
        image::Rgb([if ink { 42 } else { 232 }; 3])
    })
}
fn scroll(page: &RgbImage, i: u32) -> RgbImage {
    let (w, h) = page.dimensions();
    let mut frame = RgbImage::from_pixel(w, h, image::Rgb([194; 3]));
    for y in 96..h - 64 {
        let offset = (y * w + 256) as usize * 3;
        let from = (((y + i * 5) % h) * w + 256) as usize * 3;
        let n = (w - 320) as usize * 3;
        frame.as_flat_samples_mut().samples[offset..offset + n]
            .copy_from_slice(&page.as_raw()[from..from + n]);
    }
    let x = 260 + i * 10 % (w - 560);
    image::imageops::replace(
        &mut frame,
        &RgbImage::from_pixel(224, 160, image::Rgb([19, 115, 236])),
        x.into(),
        400,
    );

    frame
}

// Requires a real hardware encoder. Same source and application frame
// interfaces as above, with sequential decoding and no transfer/pacing.
#[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
#[test]
#[ignore = "requires a low-latency hardware encoder"]
fn rolling_desktop_hybrid_roundtrip() {
    use crate::live::{avc, transport};
    let sid = "00000000-0000-0000-0000-000000000001";
    let (w, h) = (1920, 1080);
    let page = document(w, h);
    for (enable, mbps) in [(false, 0), (true, 0), (true, 4)] {
        let flow = Flow {
            regions: true,
            atlas: true,
            ..Default::default()
        };
        flow.avc.store(enable, Ordering::Release);
        let retry = AtomicBool::new(false);
        let (_input, rx) = async_channel::bounded(1);
        let (tx, frames) = async_channel::bounded(1);
        let (out, packets) = async_channel::bounded(2);
        let p = Profile {
            fps: 60,
            mbps,
            ..Default::default()
        };
        let mut video = avc::Decoder::default();
        let mut jpeg = transport::regions::Decoder::default();
        let mut encoded = vec![];
        let mut decoded = vec![];
        let mut total = 0;
        let mut n = 0;
        let mut sent_video = 0;
        let mut error = 0u64;
        std::thread::scope(|scope| {
            scope.spawn(|| super::super::run(sid, frames, out, rx, &retry, &flow).unwrap());
            for i in 0..180 {
                let frame = Arc::new(scroll(&page, i));
                let tick = Instant::now();
                tx.send_blocking((frame.clone(), 72, Some((w, h)), p, FrameKind::Live))
                    .unwrap();
                let Outbound::Frame(packet) = packets.recv_blocking().unwrap() else {
                    panic!()
                };
                let encode = tick.elapsed().as_micros();
                let data = &packet[36..];
                total += data.len();
                let start = Instant::now();
                let is_video = data.starts_with(b"LPH1");
                let (render, source, ack) = if is_video {
                    n += 1;
                    sent_video += data.len();
                    video.decode(data).unwrap()
                } else {
                    jpeg.decode(data, true, true).unwrap().unwrap()
                };
                if !enable || is_video {
                    decoded.push(start.elapsed().as_micros());
                    encoded.push(encode);
                }
                assert_eq!(source, Some((w, h)));
                if let Some(base) = ack {
                    flow.ack.store(base, Ordering::Release);
                }
                let pixels = render.as_bytes(0).unwrap();
                assert_eq!(pixels.len(), (w * h * 4) as usize);
                for (rgb, bgra) in frame
                    .as_raw()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(pixels.as_chunks::<4>().0)
                {
                    for k in 0..3 {
                        error += (i32::from(rgb[k]) - i32::from(bgra[2 - k])).pow(2) as u64;
                    }
                }
            }
            if enable {
                assert!(n > 80, "only {n} H264 pictures");
                tx.send_blocking((
                    Arc::new(scroll(&page, 179)),
                    72,
                    Some((w, h)),
                    p,
                    FrameKind::Still,
                ))
                .unwrap();
                let Outbound::Frame(still) = packets.recv_blocking().unwrap() else {
                    panic!()
                };
                assert!(jpeg.decode(&still[36..], true, true).unwrap().is_some());
                flow.avc.store(false, Ordering::Release);
                tx.send_blocking((
                    Arc::new(scroll(&page, 180)),
                    72,
                    Some((w, h)),
                    p,
                    FrameKind::Live,
                ))
                .unwrap();
                let Outbound::Frame(packet) = packets.recv_blocking().unwrap() else {
                    panic!()
                };
                assert!(jpeg.decode(&packet[36..], true, true).unwrap().is_some());
            }
            drop(tx);
        });
        let psnr = 10. * (255. * 255. * f64::from(w * h) * 180. * 3. / error as f64).log10();
        encoded.sort_unstable();
        decoded.sort_unstable();
        let rank = (encoded.len() * 95).div_ceil(100) - 1;
        println!(
            "1080p60 hybrid={enable} target={mbps} 180 pictures, H264={n}, all={total} bytes {:.3} Mbps, video-only {:.3} Mbps, RGB PSNR {psnr:.2} dB, p95 encode={} us, decode={} us",
            total as f64 * 8. / 3e6,
            sent_video as f64 * 480. / n.max(1) as f64 / 1e6,
            encoded[rank],
            decoded[rank]
        );
    }
}

// Time the real encode -> decode pipeline at a clocked source rate. A
// single-slot raw queue drops obsolete work before prediction, just like
// capture. Use in-memory transport or opt in to actual QUIC loopback.
#[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
#[test]
#[ignore = "requires a low-latency hardware encoder"]
fn rolling_desktop_paced() {
    use crate::live::{avc, transport};
    let sid = "00000000-0000-0000-0000-000000000001";
    let page = document(1920, 1080);
    // Run past two nominal GOP intervals at 60 fps.
    let quic = std::env::var_os("LUMAPIER_FRAME_QUIC").is_some();
    let soak = std::env::var_os("LUMAPIER_FRAME_SOAK").is_some();
    let duration = Duration::from_secs(if soak { 68 } else { 22 });
    for (name, mbps, direct, fps) in [
        ("limited", 4, false, 60),
        ("auto", 0, false, 30),
        ("direct", 0, true, 60),
        ("weak", 2, false, 30),
        ("limited2", 4, false, 60),
    ] {
        if (soak || quic) && !matches!(name, "limited" | "direct") {
            continue;
        }
        let flow = Flow {
            regions: true,
            atlas: true,
            ..Default::default()
        };
        flow.avc.store(true, Ordering::Release);
        let retry = AtomicBool::new(false);
        let (_input, rx) = async_channel::bounded(1);
        let (tx, frames) = async_channel::bounded(1);
        let (out, packets) = async_channel::bounded(4);
        let p = Profile {
            fps,
            mbps,
            ..Default::default()
        };
        let begin = Instant::now();
        let mut records = Vec::with_capacity((duration.as_secs() * 64) as usize);
        let mut totals = [(0usize, 0usize, 0usize); 2];
        std::thread::scope(|scope| {
            scope.spawn(|| super::super::run(sid, frames, out, rx, &retry, &flow).unwrap());
            let packets = if quic {
                let (to_decoder, from_quic) = async_channel::bounded(4);
                scope.spawn(move || crate::live::lan::tests::video_loopback(packets, to_decoder));
                from_quic
            } else {
                packets
            };
            let (totals, records, decode_flow) = (&mut totals, &mut records, &flow);
            scope.spawn(move || {
                let mut jpeg = transport::regions::Decoder::default();
                let mut video = avc::Decoder::default();
                while let Ok(Outbound::Frame(packet)) = packets.recv_blocking() {
                    let data = &packet[36..];
                    let predictive = data.starts_with(b"LPH1");
                    let input_at = begin.elapsed().as_micros();
                    if totals[0].0 + totals[1].0 < 2
                        || (predictive && totals[0].2 + totals[1].2 == 0)
                    {
                        println!(
                            "t={}ms {} {} B",
                            begin.elapsed().as_millis(),
                            if predictive { "AVC" } else { "JPEG" },
                            data.len()
                        );
                    }
                    let (image, src, ack) = if predictive {
                        video.decode(data).unwrap()
                    } else {
                        jpeg.decode(data, true, true).unwrap().unwrap()
                    };
                    assert_eq!(src, Some((1920, 1080)));
                    if let Some(base) = ack {
                        decode_flow.ack.store(base, Ordering::Release);
                    }
                    assert_eq!(image.as_bytes(0).unwrap().len(), 1920 * 1080 * 4);
                    let at = begin.elapsed();
                    records.push((
                        input_at,
                        at.as_micros(),
                        data.len(),
                        if predictive {
                            if data[8] == 1 { "I" } else { "P" }
                        } else if data[0] == 255 {
                            "J"
                        } else {
                            "D"
                        },
                    ));
                    if at < duration {
                        let (count, bytes, video) = &mut totals[usize::from(at.as_secs() >= 4)];
                        *count += 1;
                        *bytes += data.len();
                        *video += usize::from(predictive);
                    }
                }
            });
            let interval = Duration::from_secs_f64(1. / f64::from(fps));
            let mut next = begin;
            while begin.elapsed() < duration {
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                let now = Instant::now();
                let (delay, quality, _) = flow.rate.lock().unwrap().plan(p, now, direct);
                if !delay.is_zero() {
                    next = now + delay;
                    continue;
                }
                let i = (now.duration_since(begin).as_secs_f64() * 60.) as u32;
                let frame = Arc::new(scroll(&page, i));
                tx.force_send((frame, quality, Some((1920, 1080)), p, FrameKind::Live))
                    .unwrap();
                next = (next + interval).max(now);
            }
            drop(tx);
        });
        // Print only after the timed section. No desktop pixels or device IDs.
        let trace = std::env::var_os("LUMAPIER_FRAME_TRACE").is_some();
        if trace {
            for (a, b, bytes, kind) in &records {
                println!("T {name} {a} {b} {bytes} {kind}");
            }
        }
        for start in [0, 4_000_000] {
            let mut gaps: Vec<_> = records
                .windows(2)
                .filter(|pair| pair[0].1 >= start && pair[1].1 < duration.as_micros())
                .map(|pair| pair[1].1 - pair[0].1)
                .collect();
            gaps.sort_unstable();
            assert!(!gaps.is_empty());
            println!(
                "case={name} from={start}us p99_us={} max_us={} over100ms={}",
                gaps[(gaps.len() * 99).div_ceil(100) - 1],
                gaps.last().unwrap(),
                gaps.iter().filter(|&&gap| gap > 100_000).count()
            );
        }
        for ((count, bytes, n), seconds) in
            totals.into_iter().zip([4., duration.as_secs_f64() - 4.])
        {
            println!(
                "paced target={mbps} case={name} window={seconds}s: decoded={count}, H264={n}, {:.2} fps, {:.3} Mbps",
                count as f64 / seconds,
                bytes as f64 * 8. / 1e6 / seconds
            );
        }
        // A few P pictures at the beginning can mask a permanent JPEG
        // fallback for the rest of a minute. This fixture never stops
        // scrolling. Exclude frames drained after the sender stopped.
        if soak {
            let end = duration.as_micros();
            let tail = end - 10_000_000..end;
            let mut decoded = 0;
            let mut video = 0;
            let mut predicted = 0;
            let mut last = tail.start;
            let mut longest = 0;
            let mut bytes = 0;
            for &(_, at, size, kind) in &records {
                if tail.contains(&at) {
                    decoded += 1;
                    bytes += size;
                    video += usize::from(matches!(kind, "I" | "P"));
                    predicted += usize::from(kind == "P");
                    longest = longest.max(at - last);
                    last = at;
                }
            }
            let max_us = longest.max(end - last);
            println!(
                "case={name} last 10s: decoded={decoded}, H264={video}, P={predicted}, max_us={max_us}, {:.3} Mbps",
                bytes as f64 * 8. / 10e6
            );
            assert!(
                predicted > 0,
                "{name}: no H.264 P picture in the final 10 seconds"
            );
        }
        assert!(totals[1].2 > 10);
    }
}
