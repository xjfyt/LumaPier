//! Comparable geometry to tools/mf-probe, using the actual RGB sender.
//! Synthetic delivery acknowledges the base after one or four frames, without
//! network loss or pacing. This measures payload demand, not remote FPS.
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
    let page = RgbImage::from_fn(w, h, |x, y| {
        let glyph = (x / 15 + y / 31 * 997).wrapping_mul(0x9e3779b9);
        let ink = x % 15 < 12
            && y % 31 < 20
            && x % 660 < 600
            && ((glyph >> ((x % 15 + y % 31) % 32)) & 1) != 0;
        image::Rgb([if ink { 42 } else { 232 }; 3])
    });
    let start = Instant::now();
    let mut bytes = 0;
    let mut scrolls = 0;
    let mut full = 0;
    let mut times = Vec::new();
    for i in 0..180 {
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
