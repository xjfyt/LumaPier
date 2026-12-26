//! Opt-in observer for tools/office.html only. The normal client does not
//! include this module. Never pass an image, packet or free text to the writer.
use super::{MediaPath, RenderImage};
use std::{
    cell::Cell,
    fs::File,
    io::{self, BufWriter, Write},
    path::PathBuf,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

enum Event {
    Received(usize, MediaPath),
    Decoded,
    Prepaint(Frame),
}

type Row = (u128, Event);
const LIMIT: Duration = Duration::from_secs(15 * 60);
static LOST: AtomicBool = AtomicBool::new(false);

struct Trace {
    start: Instant,
    tx: SyncSender<Row>,
}

fn trace() -> Option<&'static Trace> {
    static TRACE: OnceLock<Option<Trace>> = OnceLock::new();
    if cfg!(test) || LOST.load(Ordering::Relaxed) {
        return None;
    }
    let trace = TRACE
        .get_or_init(|| {
            let path = PathBuf::from(std::env::var_os("LUMAPIER_OFFICE_TRACE")?);
            if !path.is_absolute() {
                return None;
            }
            let (tx, rx) = mpsc::sync_channel(1024);
            let start = Instant::now();
            std::thread::Builder::new()
                .name("office-observer".into())
                .spawn(move || {
                    if write(path, rx, start).is_err() {
                        LOST.store(true, Ordering::Relaxed);
                    }
                })
                .ok()?;
            Some(Trace { start, tx })
        })
        .as_ref()?;
    (trace.start.elapsed() < LIMIT).then_some(trace)
}

impl Trace {
    fn record(&self, event: Event) {
        if self
            .tx
            .try_send((self.start.elapsed().as_micros(), event))
            .is_err()
        {
            LOST.store(true, Ordering::Relaxed);
        }
    }
}

fn write(path: PathBuf, rx: Receiver<Row>, start: Instant) -> io::Result<()> {
    let mut stream = BufWriter::new(File::create_new(path)?);
    let mut motion = Progress::default();
    let mut flushed = Instant::now();
    let interval = Duration::from_millis(250);
    loop {
        if LOST.load(Ordering::Relaxed) {
            writeln!(stream, "0,3")?;
            return stream.flush();
        }
        if flushed.elapsed() >= interval {
            stream.flush()?;
            flushed = Instant::now();
        }
        let (t, event) = match rx.recv_timeout(interval) {
            Ok(row) => row,
            Err(RecvTimeoutError::Timeout) if start.elapsed() < LIMIT => continue,
            Err(_) => return stream.flush(),
        };
        motion.row(&mut stream, t, event)?;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Marker {
    scene: u8,
    phase: u8,
    frames: u16,
}

#[derive(Clone, Copy)]
struct Frame {
    width: u32,
    height: u32,
    marker: Option<Marker>,
}

// Only the first visible prepaint consumes the sample. A later image gets
// its own slot, so a pending GPUI callback cannot steal the next sample.
// No image data or identifier ever enters the queue.
#[derive(Clone, Default)]
pub(super) struct Pending(Option<Rc<Cell<Option<Frame>>>>);

impl Pending {
    pub(super) fn update(&mut self, image: &RenderImage, source: Option<(u32, u32)>) {
        self.0 = trace().map(|_| {
            let size = image.size(0);
            let (width, height) = (size.width.0 as u32, size.height.0 as u32);
            let target = (width, height);
            let marker = image
                .as_bytes(0)
                .and_then(|bytes| read_marker(bytes, target, source.unwrap_or(target)));
            Rc::new(Cell::new(Some(Frame {
                width,
                height,
                marker,
            })))
        });
    }

    pub(super) fn prepaint(&self) {
        if let Some(slot) = &self.0
            && let Some(frame) = slot.take()
            && let Some(out) = trace()
        {
            out.record(Event::Prepaint(frame));
        }
    }
}

// Only the writer retains source counters, for one 60 s fast scroll.
// Estimate excess age using steady source progress and the viewer's
// prepaint clock. This cannot measure input delay or screen presentation.
#[derive(Default)]
struct Scroll {
    samples: Vec<(u128, u16)>,
    rejected: bool,
}

impl Scroll {
    const MAX: usize = 16_384;

    fn observe(&mut self, t: u128, marker: Option<Marker>) -> Option<(i64, u128, u128)> {
        let Some(marker) = marker else {
            self.rejected |= !self.samples.is_empty();
            return None;
        };
        if marker.scene != 2 {
            *self = Self::default();
        } else if marker.phase == 3 {
            return std::mem::take(self).finish(t, marker.frames);
        } else if self.samples.len() == Self::MAX
            || self
                .samples
                .last()
                .is_some_and(|&(at, count)| t <= at || marker.frames < count)
        {
            self.rejected = true;
        } else if !self.rejected {
            self.samples.push((t, marker.frames));
        }
        None
    }

    fn finish(self, end: u128, total: u16) -> Option<(i64, u128, u128)> {
        let &(start, first) = self.samples.first()?;
        let &(last, count) = self.samples.last()?;
        if self.rejected
            || self.samples.len() < 5
            || total == 0
            || first > total / 10
            || count > total
            || total - count > total / 10
            || !(58_000_000..=62_000_000).contains(&end.checked_sub(start)?)
            || !(1..=2_000_000).contains(&end.checked_sub(last)?)
        {
            return None;
        }
        // Keep ages scaled by the final callback count so ties at exactly
        // 0.5 or 1 second are excluded even for fractional source rates.
        let scale = i64::from(total);
        let age = |&(at, frame): &(u128, u16)| {
            (at - start) as i64 * scale - i64::from(frame) * 60_000_000
        };
        let mut ages: Vec<_> = self.samples.iter().map(age).collect();
        let p5 = (ages.len() - 1) / 20;
        let baseline = *ages.select_nth_unstable(p5).1;
        let (mut peak, mut half, mut whole) = (0, 0, 0);
        let mut next = end;
        for sample in self.samples.iter().rev() {
            let lag = age(sample) - baseline;
            peak = peak.max(lag);
            if lag > 500_000 * scale {
                half += next - sample.0;
            }
            if lag > 1_000_000 * scale {
                whole += next - sample.0;
            }
            next = sample.0;
        }
        // Round the peak up to preserve the strict thresholds at microsecond resolution.
        Some(((peak + scale - 1) / scale, half, whole))
    }
}

// Only direction, final totals and aggregate times leave the writer.
#[derive(Default)]
struct Progress {
    scene: u8,
    maximum: u16,
    scroll: Scroll,
}

impl Progress {
    fn row(&mut self, out: &mut impl Write, t: u128, event: Event) -> io::Result<()> {
        match event {
            Event::Received(bytes, route) => {
                let path = match route {
                    MediaPath::Relay => 0,
                    MediaPath::Lan => 1,
                    MediaPath::Tailnet => 2,
                };
                writeln!(out, "{t},0,{bytes},{path}")
            }
            Event::Decoded => writeln!(out, "{t},1"),
            Event::Prepaint(Frame {
                width,
                height,
                marker,
            }) => {
                let lag = self.scroll.observe(t, marker);
                let Some(Marker {
                    scene,
                    phase,
                    frames,
                }) = marker
                else {
                    return writeln!(out, "{t},2,{width},{height},0,0,0");
                };
                if self.scene != scene || phase != 2 {
                    self.scene = scene;
                    self.maximum = 0;
                }
                let value = match phase {
                    2 => {
                        let change = (i32::from(frames) - i32::from(self.maximum)).signum();
                        self.maximum = self.maximum.max(frames);
                        change
                    }
                    3 => i32::from(frames),
                    _ => 0,
                };
                write!(out, "{t},2,{width},{height},{scene},{phase},{value}")?;
                if let Some((peak, half, whole)) = lag {
                    write!(out, ",{peak},{half},{whole}")?;
                }
                writeln!(out)
            }
        }
    }
}

pub(super) fn received(bytes: usize, path: MediaPath) {
    if let Some(out) = trace() {
        out.record(Event::Received(bytes, path));
    }
}

pub(super) fn decoded() {
    if let Some(out) = trace() {
        out.record(Event::Decoded);
    }
}

// office.html compensates for devicePixelRatio. Project both samples from
// the source desktop before reading the two interior points per cell.
// The feedback cell (bit 25) is deliberately never sampled or recorded.
fn read_marker(bytes: &[u8], (w, h): (u32, u32), (sw, sh): (u32, u32)) -> Option<Marker> {
    if !(1..=3840).contains(&w) || !(1..=2160).contains(&h) || sw < 912 || sh < 48 {
        return None;
    }
    let sample = |x: u32, y: u32| {
        let at = ((y * h / sh) * w + x * w / sw) as usize * 4;
        match bytes.get(at..at + 3)? {
            [0..=72, 0..=72, 0..=72] => Some(0),
            [184..=255, 184..=255, 184..=255] => Some(1),
            _ => None,
        }
    };
    let mut word = 0;
    for i in 0..28 {
        if i == 25 {
            continue;
        }
        let bit = sample(20 + 32 * i, 20)?;
        if sample(28 + 32 * i, 28)? != bit {
            return None;
        }
        word |= bit << i;
        if i == 5 && word != 0b001101 {
            return None;
        }
    }
    let scene = ((word >> 6) & 7) as u8;
    let phase = (word >> 26) as u8;
    match (scene, phase) {
        (1, 1..=3) | (2 | 4, 2 | 3) | (3, 0) => Some(Marker {
            scene,
            phase,
            frames: (word >> 9) as u16,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_motion_direction_and_final_total_leave_the_writer() {
        let mut out = Vec::new();
        let mut progress = Progress::default();
        progress
            .row(&mut out, 0, Event::Received(6300, MediaPath::Lan))
            .unwrap();
        progress.row(&mut out, 100, Event::Decoded).unwrap();
        for (phase, frames) in [(2, 530), (2, 530), (2, 529), (3, 639), (2, 1)] {
            let frame = Frame {
                width: 1280,
                height: 720,
                marker: Some(Marker {
                    scene: 1,
                    phase,
                    frames,
                }),
            };
            progress.row(&mut out, 180, Event::Prepaint(frame)).unwrap();
        }
        let expected = concat!(
            "0,0,6300,1\n100,1\n",
            "180,2,1280,720,1,2,1\n",
            "180,2,1280,720,1,2,0\n",
            "180,2,1280,720,1,2,-1\n",
            "180,2,1280,720,1,3,639\n",
            "180,2,1280,720,1,2,1\n",
        );
        assert_eq!(out, expected.as_bytes());
    }

    fn scroll(progress: &mut Progress, t: u128, phase: u8, frames: u16) -> String {
        let frame = Frame {
            width: 1920,
            height: 1080,
            marker: Some(Marker {
                scene: 2,
                phase,
                frames,
            }),
        };
        let mut out = Vec::new();
        progress.row(&mut out, t, Event::Prepaint(frame)).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn only_the_first_stop_reports_excess_age_and_strict_threshold_durations() {
        let mut p = Progress::default();
        for (s, count) in [(0, 0), (1, 5), (2, 10), (3, 10), (4, 40), (59, 590)] {
            let row = scroll(&mut p, 123 + s * 1_000_000, 2, count);
            assert_eq!(row.split(',').count(), 7);
        }
        // Ages of 0.5 s, 1 s and 2 s last one second each. A repeated
        // source marker still counts as an observed age at prepaint.
        assert_eq!(
            scroll(&mut p, 60_000_123, 3, 600),
            "60000123,2,1920,1080,2,3,600,2000000,2000000,1000000\n"
        );
        assert_eq!(
            scroll(&mut p, 61_000_123, 3, 600),
            "61000123,2,1920,1080,2,3,600\n"
        );
    }

    #[test]
    fn fifth_percentile_removes_an_early_outlier() {
        let mut s = Scroll::default();
        let offset = u128::MAX - 60_000_000;
        s.samples.push((offset, 10));
        for i in 1..60u16 {
            s.samples.push((offset + u128::from(i) * 1_000_000, i * 10));
        }
        assert_eq!(s.finish(u128::MAX, 600), Some((0, 0, 0)));
    }

    #[test]
    fn broken_or_overlong_scroll_cannot_supply_partial_lag() {
        for (t, n) in [(3, 40), (4, 20), (4, 601)] {
            let mut p = Progress::default();
            for (s, count) in [(0, 0), (1, 10), (2, 20), (3, 30), (t, n), (59, 590)] {
                scroll(&mut p, s * 1_000_000, 2, count);
            }
            assert_eq!(scroll(&mut p, 60_000_000, 3, 600).split(',').count(), 7);
        }
        let mut s = Scroll::default();
        for i in 0..=Scroll::MAX {
            let marker = Marker {
                scene: 2,
                phase: 2,
                frames: i as u16,
            };
            s.observe(i as u128 * 3600, Some(marker));
        }
        assert_eq!(s.samples.len(), Scroll::MAX);
        assert_eq!(s.finish(60_000_000, Scroll::MAX as u16), None);
    }

    #[test]
    fn missing_marker_or_bad_boundaries_do_not_report_lag() {
        let series = || Scroll {
            samples: vec![
                (0, 0),
                (1_000_000, 1),
                (2_000_000, 2),
                (3_000_000, 3),
                (59_000_000, 59),
            ],
            ..Scroll::default()
        };
        assert_eq!(series().finish(60_000_000, 60), Some((0, 0, 0)));
        assert_eq!(series().finish(60_000_000, 0), None);
        assert_eq!(series().finish(60_000_000, 58), None);
        assert_eq!(series().finish(60_000_000, 90), None);
        assert_eq!(series().finish(58_000_000, 60), None);
        assert_eq!(series().finish(62_000_000, 60), None);
        let mut s = series();
        s.observe(59_500_000, None);
        assert_eq!(s.finish(60_000_000, 60), None);
    }

    #[test]
    fn scaled_markers_ignore_feedback_and_reject_unrelated_pixels() {
        for (sw, w) in [
            (1920u32, 1920u32),
            (1920, 1600),
            (1920, 1280),
            (1920, 960),
            (2560, 1920),
            (3840, 1920),
            (3840, 960),
        ] {
            let size = (w, w * 9 / 16);
            let source = (sw, sw * 9 / 16);
            let read = |pixels: &[u8]| read_marker(pixels, size, source);
            let mut row = vec![0; w as usize * 48 * 4];
            assert_eq!(read(&row), None);
            for feedback in [0, 1] {
                let word = 13 | (2 << 6) | (1914 << 9) | (feedback << 25) | (3 << 26);
                for y in 8..40 {
                    for x in 8..904 {
                        let on = word >> ((x - 8) / 32) & 1;
                        let p = ((y * size.1 / source.1) * w + x * w / source.0) as usize * 4;
                        row[p..p + 3].fill(if on == 1 { 248 } else { 8 });
                    }
                }
                assert_eq!(
                    read(&row),
                    Some(Marker {
                        scene: 2,
                        phase: 3,
                        frames: 1914
                    })
                );
            }
            row.fill(120);
            assert_eq!(read(&row), None);
            assert_eq!(read(&row[..47]), None);
        }
    }
}
