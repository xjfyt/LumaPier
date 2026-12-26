//! LPH1 carries exactly one Annex B access unit. Hardware clients can
//! interleave it with independent JPEGs without changing the JPEG base.
mod color;
mod motion;
use super::RenderImage;
use image::RgbImage;
pub(super) use motion::Motion;
use std::{ffi::c_void, ptr::NonNull, sync::Arc};

const LIMIT: usize = 1 << 20;
const HEADER: usize = 17;
pub(super) type Decoded = (Arc<RenderImage>, Option<(u32, u32)>, Option<u32>);

#[cfg(windows)]
pub(crate) fn available() -> bool {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{s, w};
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // Keep the system module alive for the process lifetime (delay import).
    *FOUND.get_or_init(|| unsafe {
        LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .is_ok_and(|m| GetProcAddress(m, s!("MFTEnum2")).is_some())
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn available() -> bool {
    true
}

unsafe extern "C" {
    fn lp_enc_new(w: u32, h: u32, fps: u32, bps: u32) -> *mut c_void;
    #[cfg(windows)]
    fn lp_enc_new_cut(
        w: u32,
        h: u32,
        fps: u32,
        bps: *mut u32,
        slot: *const c_void,
        peek: unsafe extern "C" fn(*const c_void, u32) -> u32,
    ) -> *mut c_void;
    fn lp_enc_frame(ctx: *mut c_void, nv12: *const u8, size: u32, out: *mut u8, cap: u32) -> i32;
    #[cfg(windows)]
    fn lp_enc_prepare_inputs(ctx: *mut c_void) -> i32;
    #[cfg(windows)]
    fn lp_enc_set_bitrate(ctx: *mut c_void, bps: u32) -> i32;
    fn lp_enc_request_idr(ctx: *mut c_void) -> i32;
    fn lp_enc_free(ctx: *mut c_void);
    fn lp_dec_new(w: u32, h: u32) -> *mut c_void;
    #[cfg(windows)]
    fn lp_dec_memory(w: u32, h: u32) -> *mut c_void;
    #[cfg(windows)]
    fn lp_dec_readback_us(ctx: *const c_void) -> i64;
    fn lp_dec_frame(ctx: *mut c_void, data: *const u8, size: u32, out: *mut u8, cap: u32) -> i32;
    #[cfg(windows)]
    fn lp_dec_stage(ctx: *mut c_void, data: *const u8, size: u32) -> i32;
    #[cfg(windows)]
    fn lp_dec_present(ctx: *mut c_void, out: *mut u8, cap: u32) -> i32;
    fn lp_dec_free(ctx: *mut c_void);
}

fn valid(w: u32, h: u32) -> bool {
    (64..=3840).contains(&w) && (64..=2160).contains(&h) && (w | h) & 1 == 0
}

fn annex_b(data: &[u8]) -> Option<bool> {
    if !data.starts_with(&[0, 0, 1]) && !data.starts_with(&[0, 0, 0, 1]) {
        return None;
    }
    let mut slices = 0;
    // A four-byte start code contains the same three-byte suffix.
    for nal in data.windows(4).filter(|b| b[..3] == [0, 0, 1]) {
        match nal[3] & 31 {
            1 => slices |= 1,
            5 => slices |= 2,
            _ => {}
        }
    }
    match slices {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

// A bitrate change can restart the sender's sequence without changing
// dimensions. Only reuse a Windows MFT for a self-contained IDR. Parameter
// bytes can change, but the slice must refer to the new PPS and SPS.
#[cfg(windows)]
fn restart_idr(data: &[u8]) -> bool {
    // Unsigned Exp-Golomb prefixes for IDs (0..255) and the first I slice.
    // These short fields cannot span an emulation-prevention sequence.
    fn fields<const N: usize>(bytes: &[u8]) -> Option<[u16; N]> {
        let mut bits = bytes
            .iter()
            .flat_map(|b| (0..8).rev().map(move |i| b >> i & 1));
        let mut out = [0; N];
        for field in &mut out {
            let zeros = bits.by_ref().take(9).position(|bit| bit == 1)?;
            let mut value = 1;
            for _ in 0..zeros {
                value = (value << 1) | u16::from(bits.next()?);
            }
            *field = value - 1;
        }
        Some(out)
    }

    let mut starts = data
        .windows(3)
        .enumerate()
        .filter_map(|(i, b)| (b == [0, 0, 1]).then_some(i))
        .peekable();
    let (mut sps, mut pps) = (None, None);
    while let Some(i) = starts.next() {
        let end = starts.peek().copied().unwrap_or(data.len());
        let Some((&header, body)) = data[i + 3..end].split_first() else {
            return false;
        };
        // Exclude the extra zero of a four-byte start code and trailing padding.
        let Some(last) = body.iter().rposition(|&b| b != 0) else {
            return false;
        };
        let body = &body[..=last];
        if header & 0x80 != 0 {
            return false;
        }
        match header & 31 {
            6 | 9 => continue, // SEI, AUD
            _ if header & 0x60 == 0 => return false,
            7 if sps.is_none() && (5..=65535).contains(&body.len()) => {
                let Some([id @ 0..=31]) = fields(&body[3..]) else {
                    return false;
                };
                sps = Some(id);
            }
            8 if pps.is_none() && (2..=65535).contains(&body.len()) => {
                let Some([id @ 0..=255, parent]) = fields(body) else {
                    return false;
                };
                if sps != Some(parent) {
                    return false;
                }
                pps = Some(id);
            }
            // Leave multi-slice and unfamiliar layouts on the fresh decoder path.
            5 if end == data.len() && body.len() >= 2 => {
                return matches!(fields(body), Some([0, 2 | 7, id]) if pps == Some(id));
            }
            _ => return false,
        }
    }
    false
}

// Do not seal the slot here. A later candidate or the final readiness
// check may still receive a correction while SetOutputType is in flight.
#[cfg(windows)]
unsafe extern "C" fn peek_cut(slot: *const c_void, fallback: u32) -> u32 {
    // SAFETY: open borrows this exact OnceLock for the whole synchronous call.
    let cut = unsafe { &*slot.cast::<std::sync::OnceLock<u32>>() };
    cut.get().copied().unwrap_or(fallback)
}

struct Encoder {
    handle: NonNull<c_void>,
    nv12: Vec<u8>,
    buffer: Vec<u8>,
    size: (u32, u32),
    seq: u32,
}
impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: unique owner, used and dropped on the creating thread.
        unsafe {
            lp_enc_free(self.handle.as_ptr());
        }
    }
}
impl Encoder {
    fn new(size: (u32, u32), fps: u8, mut bps: u32) -> Option<Self> {
        Self::open(size, fps, &mut bps, None)
    }

    fn open(
        (w, h): (u32, u32),
        fps: u8,
        bps: &mut u32,
        cut: Option<&std::sync::OnceLock<u32>>,
    ) -> Option<Self> {
        if !valid(w, h) || !available() {
            return None;
        }
        // SAFETY: bounds checked above. Native setup only borrows slot and bps
        // on this thread and writes bps only for a successfully opened device.
        let raw = match cut {
            #[cfg(windows)]
            Some(slot) => unsafe {
                lp_enc_new_cut(
                    w,
                    h,
                    fps.into(),
                    bps,
                    std::ptr::from_ref(slot).cast(),
                    peek_cut,
                )
            },
            _ => unsafe { lp_enc_new(w, h, fps.into(), *bps) },
        };
        let handle = NonNull::new(raw)?;
        Some(Self {
            handle,
            nv12: vec![0; (w * h * 3 / 2) as usize],
            buffer: vec![0; LIMIT - HEADER],
            size: (w, h),
            seq: 0,
        })
    }
    #[cfg(windows)]
    fn prepare_inputs(&mut self) -> bool {
        // SAFETY: same thread, exclusive handle, before the first frame.
        self.seq == 0 && unsafe { lp_enc_prepare_inputs(self.handle.as_ptr()) == 1 }
    }
    #[cfg(windows)]
    fn set_bitrate(&mut self, bps: u32) -> bool {
        // SAFETY: same worker and live encoder handle as encode().
        unsafe { lp_enc_set_bitrate(self.handle.as_ptr(), bps) == 1 }
    }
    fn request_idr(&mut self) -> bool {
        // SAFETY: same worker and live encoder handle as encode().
        self.seq == 0 || unsafe { lp_enc_request_idr(self.handle.as_ptr()) == 1 }
    }
    fn encode(&mut self, rgb: &RgbImage, source: (u32, u32), sid: &str) -> Option<Vec<u8>> {
        let (w, h) = self.size;
        if rgb.dimensions() != self.size
            || ![source.0, source.1].iter().all(|n| (1..=65535).contains(n))
        {
            return None;
        }
        color::to_nv12(rgb.as_raw(), w as usize, h as usize, &mut self.nv12);
        // SAFETY: one tightly packed NV12 image and a separate bounded output.
        let n = unsafe {
            lp_enc_frame(
                self.handle.as_ptr(),
                self.nv12.as_ptr(),
                self.nv12.len() as u32,
                self.buffer.as_mut_ptr(),
                self.buffer.len() as u32,
            )
        };
        let unit = self.buffer.get(..usize::try_from(n).ok()?)?;
        let key = annex_b(unit)?;
        if self.seq == 0 && !key {
            return None;
        }
        self.seq = self.seq.checked_add(1)?;
        let mut packet = Vec::with_capacity(sid.len() + HEADER + unit.len());
        packet.extend_from_slice(sid.as_bytes());
        packet.extend_from_slice(b"LPH1");
        packet.extend_from_slice(&self.seq.to_be_bytes());
        packet.push(u8::from(key));
        for v in [w, h, source.0, source.1] {
            packet.extend_from_slice(&(v as u16).to_be_bytes());
        }
        packet.extend_from_slice(unit);
        Some(packet)
    }
}

struct Reader {
    handle: NonNull<c_void>,
    size: (u32, u32),
    seq: u32,
    pixels: Vec<u8>,
}

// Neither an unused transform nor a retired one counts as a reference.
// Keep both on the active decoder's thread and COM apartment.
#[cfg(windows)]
pub(super) struct Standby(Reader);

impl Reader {
    fn read(&mut self, unit: &[u8]) -> bool {
        // SAFETY: bounded AU, exact writable output size, synchronous native call.
        let n = unsafe {
            lp_dec_frame(
                self.handle.as_ptr(),
                unit.as_ptr(),
                unit.len() as u32,
                self.pixels.as_mut_ptr(),
                self.pixels.len() as u32,
            )
        };
        n == self.pixels.len() as i32
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: the decoder is !Send and owns its native handle.
        unsafe {
            lp_dec_free(self.handle.as_ptr());
        }
    }
}
#[derive(Default)]
pub(super) struct Decoder(Option<Reader>);
struct Header {
    seq: u32,
    key: bool,
    size: (u32, u32),
    source: (u32, u32),
}
impl Header {
    fn parse(packet: &[u8]) -> Option<Self> {
        if packet.len() > LIMIT || !packet.starts_with(b"LPH1") {
            return None;
        }
        let unit = packet.get(HEADER..)?;
        let seq = u32::from_be_bytes(packet[4..8].try_into().ok()?);
        let key = annex_b(unit)?;
        let [w, h, sw, sh] =
            [9, 11, 13, 15].map(|i| u32::from(u16::from_be_bytes([packet[i], packet[i + 1]])));
        if seq == 0 || u8::from(key) != packet[8] || !valid(w, h) || sw == 0 || sh == 0 {
            return None;
        }
        Some(Self {
            seq,
            key,
            size: (w, h),
            source: (sw, sh),
        })
    }
}
impl Decoder {
    #[cfg(windows)]
    pub(super) fn readback_us(&self) -> Option<u64> {
        let reader = self.0.as_ref()?;
        // SAFETY: synchronous read of the live decoder on its owning thread.
        let micros = unsafe { lp_dec_readback_us(reader.handle.as_ptr()) };
        u64::try_from(micros).ok()
    }

    #[cfg(windows)]
    pub(super) fn prepare_memory(&self) -> Option<Standby> {
        let (w, h) = self.0.as_ref()?.size;
        if w * h > 1920 * 1080 || self.readback_us().is_none() {
            return None;
        }
        // SAFETY: the current reader's dimensions have already passed
        // header validation. The native factory checks them again.
        let handle = NonNull::new(unsafe { lp_dec_memory(w, h) })?;
        Some(Standby(Reader {
            handle,
            size: (w, h),
            seq: 0,
            pixels: vec![0; (w * h * 3 / 2) as usize],
        }))
    }

    // A repair IDR may continue the sender's sequence. Keep the active
    // transform until the candidate has produced the expected NV12.
    #[cfg(windows)]
    pub(super) fn try_memory(&mut self, standby: &mut Standby, packet: &[u8]) -> Option<Decoded> {
        let header = Header::parse(packet)?;
        let unit = &packet[HEADER..];
        let Standby(candidate) = standby;
        if !header.key
            || candidate.seq != 0
            || candidate.size != header.size
            || self.0.as_ref()?.size != header.size
            || self.readback_us().is_none()
            || !restart_idr(unit)
            || !candidate.read(unit)
        {
            return None;
        }
        candidate.seq = header.seq;
        std::mem::swap(self.0.as_mut()?, candidate);
        self.picture(header.source)
    }

    // Only a valid predictive picture with a missing dependency can ask
    // for another key frame. Malformed input takes the JPEG fallback.
    pub(super) fn missing_reference(&self, packet: &[u8]) -> bool {
        if packet.get(8) != Some(&0) {
            return false;
        }
        if let Some(reader) = &self.0
            && packet[4..8] == reader.seq.wrapping_add(1).to_be_bytes()
        {
            return false;
        }
        Header::parse(packet)
            .is_some_and(|header| self.0.as_ref().is_none_or(|r| r.size == header.size))
    }

    pub(super) fn decode(&mut self, packet: &[u8]) -> Option<Decoded> {
        let Header {
            seq,
            key,
            size: (w, h),
            source: (sw, sh),
        } = Header::parse(packet)?;
        let unit = &packet[HEADER..];
        // If the MFT rejects the new stream, discard it and retry this same
        // independent picture once with the original initialization path.
        #[cfg(windows)]
        let reused = key
            && seq == 1
            && self
                .0
                .as_mut()
                .is_some_and(|r| r.size == (w, h) && restart_idr(unit) && r.read(unit));
        #[cfg(not(windows))]
        let reused = false;
        if !reused && key && (seq == 1 || self.0.as_ref().is_none_or(|r| r.size != (w, h))) {
            if !available() {
                return None;
            }
            self.0 = None;
            // SAFETY: bounded dimensions. The native shim also checks the
            // actual output layout against them before copying any pixels.
            let handle = NonNull::new(unsafe { lp_dec_new(w, h) })?;
            self.0 = Some(Reader {
                handle,
                size: (w, h),
                seq: 0,
                pixels: vec![0; (w * h * 3 / 2) as usize],
            });
        }
        let reader = self.0.as_mut()?;
        if reader.size != (w, h) || (!key && reader.seq.checked_add(1) != Some(seq)) {
            return None;
        }
        if !reused && !reader.read(unit) {
            return None;
        }
        reader.seq = seq;
        self.picture((sw, sh))
    }

    // Ok(None) leaves the packet untouched for the ordinary path. A new
    // output replaces the previous one only after native validation.
    #[cfg(windows)]
    pub(super) fn stage(&mut self, packet: &[u8]) -> Result<Option<(u32, u32)>, ()> {
        let Some(reader) = &mut self.0 else {
            return Ok(None);
        };
        if packet.get(8) != Some(&0) {
            return Ok(None);
        }
        let Some(header) = Header::parse(packet) else {
            return Ok(None);
        };
        if header.key || header.size != reader.size || reader.seq.checked_add(1) != Some(header.seq)
        {
            return Ok(None);
        }
        let unit = &packet[HEADER..];
        // SAFETY: same synchronous reader, bounded complete AU as in read().
        match unsafe { lp_dec_stage(reader.handle.as_ptr(), unit.as_ptr(), unit.len() as u32) } {
            0 => Ok(None),
            1 => {
                reader.seq = header.seq;
                Ok(Some(header.source))
            }
            _ => Err(()),
        }
    }

    #[cfg(windows)]
    pub(super) fn present(&mut self, source: (u32, u32)) -> Option<Decoded> {
        let reader = self.0.as_mut()?;
        // SAFETY: same thread and decoder as stage(), exact destination size.
        let n = unsafe {
            lp_dec_present(
                reader.handle.as_ptr(),
                reader.pixels.as_mut_ptr(),
                reader.pixels.len() as u32,
            )
        };
        if n != reader.pixels.len() as i32 {
            return None;
        }
        self.picture(source)
    }

    fn picture(&self, (sw, sh): (u32, u32)) -> Option<Decoded> {
        let reader = self.0.as_ref()?;
        let (w, h) = reader.size;
        let mut bgra = image::RgbaImage::new(w, h);
        color::to_bgra(&reader.pixels, w as usize, h as usize, bgra.as_mut());
        Some((
            Arc::new(RenderImage::new(vec![image::Frame::new(bgra)])),
            Some((sw, sh)),
            None,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn restart_requires_matching_in_band_parameters_before_the_idr() {
        // Only the header prefixes are used by the eligibility check.
        let sps = &b"\0\0\0\x01\x27\x64\0\x28\xac\x2b\x60"[..];
        let pps = &b"\0\0\x01\x28\xee\x3c\xb0"[..];
        let idr = &b"\0\0\0\x01\x25\x88\x80\x4f"[..];
        let aud = &b"\0\0\x01\x09\x10"[..];
        let sei = &b"\0\0\x01\x06\x80"[..];
        assert!(restart_idr(&[aud, sps, pps, sei, idr].concat()));
        let wrong_sps = &b"\0\0\x01\x28\xa0\x80"[..]; // PPS 0 uses SPS 1
        let wrong_pps = &b"\0\0\x01\x25\x88\x40"[..]; // IDR uses PPS 1
        for unit in [
            [sps, idr].concat(),
            [pps, idr].concat(),
            [pps, sps, idr].concat(),
            [sps, wrong_sps, idr].concat(),
            [sps, pps, wrong_pps].concat(),
            [sps, &pps[..5], idr].concat(),
            [sps, pps, &idr[..5]].concat(),
            [sps, pps, idr, idr].concat(),
            [sps, pps, b"\0\0\x01\x41\x88\x80"].concat(),
            [sps, pps, b"\0\0\x01\xe5\x88\x80"].concat(),
        ] {
            assert!(!restart_idr(&unit));
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a low-latency hardware encoder with single-slice IDR output"]
    fn same_size_restart_reuses_decoder_and_retries_a_rejected_idr() {
        let size = (640, 480);
        let image = RgbImage::new(size.0, size.1);
        let mut decoder = Decoder::default();
        let encode_pair = |bps| {
            let mut encoder = Encoder::new(size, 30, bps).unwrap();
            let key = encoder.encode(&image, size, "").unwrap();
            let next = encoder.encode(&image, size, "").unwrap();
            assert!(restart_idr(&key[HEADER..]));
            assert_eq!(next[8], 0);
            (key, next)
        };
        let (first, second) = encode_pair(2_000_000);
        let (restart, next) = encode_pair(900_000);
        decoder.decode(&first).unwrap();
        decoder.decode(&second).unwrap();
        let reader = decoder.0.as_mut().unwrap();
        reader.pixels.reserve_exact(1);
        let capacity = reader.pixels.capacity();
        decoder.decode(&restart).unwrap();
        assert_eq!(decoder.0.as_ref().unwrap().pixels.capacity(), capacity);
        decoder.decode(&next).unwrap();

        // The native shim refuses a short output buffer before submitting.
        // A fresh reader must receive that same IDR and preserve the next P.
        decoder.0.as_mut().unwrap().pixels.pop();
        decoder.decode(&first).unwrap();
        decoder.decode(&second).unwrap();
        assert_eq!(decoder.0.as_ref().unwrap().seq, 2);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Windows hardware encoding and a D3D11 sample allocator"]
    fn recycled_inputs_preserve_frame_order_across_an_idr() {
        let size = (1920, 1080);
        let mut encoder = Encoder::new(size, 30, 5_000_000).unwrap();
        assert!(encoder.prepare_inputs());
        assert!(!encoder.prepare_inputs());
        let mut image = RgbImage::new(size.0, size.1);
        let mut packets = Vec::new();
        for i in 0u8..10 {
            for row in image.as_chunks_mut::<{ 1920 * 3 }>().0 {
                for (bit, block) in row.as_chunks_mut::<{ 480 * 3 }>().0.iter_mut().enumerate() {
                    block.fill(if i & (1 << bit) == 0 { 32 } else { 224 });
                }
            }
            if i == 5 {
                assert!(encoder.request_idr());
            }
            let packet = encoder.encode(&image, size, "").unwrap();
            if i == 0 || i == 5 {
                assert_eq!(packet[8], 1);
            }
            packets.push(packet);
        }
        assert!(!encoder.prepare_inputs());
        drop(encoder);
        let mut decoder = Decoder::default();
        for (i, packet) in packets.iter().enumerate() {
            decoder.decode(packet).unwrap();
            let y = &decoder.0.as_ref().unwrap().pixels;
            for bit in 0..4 {
                let value = y[540 * 1920 + bit * 480 + 240];
                assert_eq!(value > 128, i & (1 << bit) != 0, "frame {i}, bit {bit}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a single-slice hardware encoder, DXVA and memory-backed decoding"]
    fn memory_repair_uses_a_complete_idr_and_preserves_the_following_reference() {
        let size = (640, 480);
        let mut encoder = Encoder::new(size, 30, 2_000_000).unwrap();
        let mut frame = RgbImage::new(size.0, size.1);
        let mut decoder = Decoder::default();
        let first = encoder.encode(&frame, size, "").unwrap();
        let second = encoder.encode(&frame, size, "").unwrap();
        assert!(encoder.request_idr());
        let repair = encoder.encode(&frame, size, "").unwrap();
        assert_eq!(repair[8], 1);
        for x in 20..80 {
            frame.put_pixel(x, 160, image::Rgb([250, 240, 120]));
        }
        let next = encoder.encode(&frame, size, "").unwrap();
        drop(encoder);

        decoder.decode(&first).unwrap();
        let gpu = decoder.0.as_ref().unwrap().handle;
        assert!(decoder.readback_us().is_some());
        let mut candidate = decoder.prepare_memory().unwrap();
        assert!(decoder.try_memory(&mut candidate, &second).is_none());
        let mut wrong = first.clone();
        wrong[9..11].copy_from_slice(&1280u16.to_be_bytes());
        assert!(decoder.try_memory(&mut candidate, &wrong).is_none());
        assert_eq!(decoder.0.as_ref().unwrap().handle, gpu);
        decoder.decode(&second).unwrap();

        let mut baseline = Decoder::default();
        baseline.decode(&repair).unwrap();
        // Reject a bad output destination and retry that very same IDR
        // on the still-live GPU. No P picture ever sees the failed reader.
        candidate.0.pixels.pop();
        assert!(decoder.try_memory(&mut candidate, &repair).is_none());
        assert_eq!(decoder.0.as_ref().unwrap().handle, gpu);
        decoder.decode(&repair).unwrap();
        decoder.decode(&next).unwrap();

        // Restart independently on the same key and compare its successor.
        let mut candidate = decoder.prepare_memory().unwrap();
        decoder.try_memory(&mut candidate, &repair).unwrap();
        assert_eq!(candidate.0.handle, gpu);
        assert!(decoder.readback_us().is_none());
        assert!(decoder.prepare_memory().is_none());
        assert_eq!(decoder.stage(&next), Ok(None));
        decoder.decode(&next).unwrap();
        baseline.decode(&next).unwrap();
        let actual = decoder.0.as_ref().unwrap();
        assert_eq!(actual.seq, 4);
        assert!(actual.pixels == baseline.0.as_ref().unwrap().pixels);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a hardware encoder and DXVA decoder with consecutive P outputs"]
    fn staged_pictures_preserve_the_last_pixels_and_the_next_reference() {
        let (w, h) = (640, 480);
        let mut encoder = Encoder::new((w, h), 30, 2_000_000).unwrap();
        let mut raw = RgbImage::new(w, h);
        let mut full = Decoder::default();
        let mut queued = Decoder::default();
        for i in 0..=4 {
            for y in 20..40 {
                for x in 10..25 {
                    raw.put_pixel(i * 40 + x, y, image::Rgb([235, 85, 71]));
                }
            }
            let unit = encoder.encode(&raw, (w, h), "").unwrap();
            full.decode(&unit).unwrap();
            if i == 0 {
                queued.decode(&unit).unwrap();
                assert_eq!(queued.stage(&unit), Ok(None));
                continue;
            }
            assert_eq!(unit[8], 0);
            if i < 4 {
                let source = queued.stage(&unit).unwrap().unwrap();
                assert_eq!(queued.stage(&unit), Ok(None));
                if i < 3 {
                    continue;
                }
                queued.present(source).unwrap();
                assert!(queued.present(source).is_none());
            } else {
                queued.decode(&unit).unwrap();
            }
            let reference = full.0.as_ref().unwrap();
            let result = queued.0.as_ref().unwrap();
            assert_eq!(reference.seq, result.seq);
            assert!(reference.pixels == result.pixels);
        }
    }

    #[test]
    fn rejects_truncated_unbounded_and_non_independent_video() {
        let mut frame =
            b"LPH1\0\0\0\x02\0\x07\x80\x04\x38\x07\x80\x04\x38\0\0\x01\x41\xff".to_vec();
        let mut d = Decoder::default();
        for end in 0..=frame.len() {
            assert!(d.decode(&frame[..end]).is_none());
        }
        assert!(d.missing_reference(&frame));
        frame[8] = 1;
        assert!(!d.missing_reference(&frame));
        assert!(d.decode(&frame).is_none());
        frame[20] = 0x65;
        frame[9] = 255;
        assert!(d.decode(&frame).is_none());
        assert!(d.0.is_none());
        assert_eq!(annex_b(&[0, 0, 0, 1, 7, 0, 0, 1, 5, 9]), Some(true));
        assert_eq!(annex_b(&[0, 0, 1, 1, 9]), Some(false));
    }
}
