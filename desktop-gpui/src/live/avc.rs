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
type Decoded = (Arc<RenderImage>, Option<(u32, u32)>, Option<u32>);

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
    fn lp_enc_frame(ctx: *mut c_void, nv12: *const u8, size: u32, out: *mut u8, cap: u32) -> i32;
    fn lp_enc_request_idr(ctx: *mut c_void) -> i32;
    fn lp_enc_free(ctx: *mut c_void);
    fn lp_dec_new(w: u32, h: u32) -> *mut c_void;
    fn lp_dec_frame(ctx: *mut c_void, data: *const u8, size: u32, out: *mut u8, cap: u32) -> i32;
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
    fn new((w, h): (u32, u32), fps: u8, bps: u32) -> Option<Self> {
        if !valid(w, h) || !available() {
            return None;
        }
        // SAFETY: dimensions and native allocation bounds checked above.
        let handle = NonNull::new(unsafe { lp_enc_new(w, h, fps.into(), bps) })?;
        Some(Self {
            handle,
            nv12: vec![0; (w * h * 3 / 2) as usize],
            buffer: vec![0; LIMIT - HEADER],
            size: (w, h),
            seq: 0,
        })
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
        if key && (seq == 1 || self.0.as_ref().is_none_or(|r| r.size != (w, h))) {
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
        // SAFETY: bounded AU, exact writable output size, synchronous native call.
        let n = unsafe {
            lp_dec_frame(
                reader.handle.as_ptr(),
                unit.as_ptr(),
                unit.len() as u32,
                reader.pixels.as_mut_ptr(),
                reader.pixels.len() as u32,
            )
        };
        if n != reader.pixels.len() as i32 {
            return None;
        }
        reader.seq = seq;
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
