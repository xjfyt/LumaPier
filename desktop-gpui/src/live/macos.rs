//! ScreenCaptureKit and ordinary user-session events for an approved session.
//! Host lives on one worker. No permission is requested during sign-in.
use super::Input;
use image::RgbImage;
use std::{
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};

const RECORD: &str = "请到「设置 → 安全 → Mac 权限」允许屏幕共享，按系统提示重新打开应用后再连接";
const CONTROL: &str = "请到「设置 → 安全 → Mac 权限」允许键鼠控制，或让对方选择观看模式";
const STOPPED: &str = "Mac 已停止共享或主屏幕发生变化，请到「设置 → 安全 → Mac 权限」检查后重连";
const INPUT_FAILED: &str = "Mac 无法接收操作，请到「设置 → 安全 → Mac 权限」检查键鼠控制权限";

#[repr(C)]
#[derive(Clone, Copy)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> Bounds;
    fn lp_mac_permissions(watch: bool) -> i32;
    fn lp_mac_pixels(display: u32, width: *mut u32, height: *mut u32);
    fn lp_mac_open(display: u32, width: u32, height: u32, fps: u8) -> *mut c_void;
    fn lp_mac_configure(handle: *mut c_void, width: u32, height: u32, fps: u8) -> bool;
    fn lp_mac_read(
        handle: *mut c_void,
        context: *mut c_void,
        acquire: unsafe extern "C" fn(*mut c_void, usize) -> *mut u8,
        force: bool,
    ) -> i32;
    fn lp_mac_close(handle: *mut c_void);
    fn lp_mac_can_control(handle: *mut c_void) -> bool;
    fn lp_mac_key(key: u16, down: bool, flags: u64) -> bool;
    fn lp_mac_pointer(
        x: f64,
        y: f64,
        button: u8,
        action: u8,
        delta: i32,
        clicks: i32,
        flags: u64,
    ) -> bool;
}

impl Bounds {
    fn frame_size(self, ceiling: (u32, u32)) -> Option<(u32, u32)> {
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width < 2.
            || self.height < 2.
        {
            return None;
        }
        let scale = (f64::from(ceiling.0) / self.width)
            .min(f64::from(ceiling.1) / self.height)
            .min(1.);
        let even = |v: f64| ((v * scale).round() as u32 & !1).max(2);
        Some((even(self.width), even(self.height)))
    }

    // Core Graphics uses global points, not the Retina capture buffer's pixels.
    fn point(self, x: u16, y: u16) -> (f64, f64) {
        let offset = |v: u16, size: f64| f64::from(v) * (size - 1.) / f64::from(u16::MAX);
        (
            self.x + offset(x, self.width),
            self.y + offset(y, self.height),
        )
    }
}

// ScreenCaptureKit can have no new sample for many ticks. Reserve output
// only after a complete sample has been locked and its dimensions checked.
#[derive(Default)]
struct CaptureBuffer {
    bytes: Vec<u8>,
    expected: usize,
}

impl CaptureBuffer {
    unsafe extern "C" fn acquire(context: *mut c_void, len: usize) -> *mut u8 {
        // SAFETY: lp_mac_read borrows the buffer synchronously and invokes
        // this callback once at most, outside the stream's sample lock.
        let output = unsafe { &mut *context.cast::<Self>() };
        if len != output.expected || len == 0 || output.bytes.try_reserve_exact(len).is_err() {
            return std::ptr::null_mut();
        }
        output.bytes.as_mut_ptr()
    }

    // SAFETY: on success the native read initialized exactly expected bytes.
    unsafe fn complete(
        &mut self,
        size: (u32, u32),
        previous: Option<&RgbImage>,
    ) -> Result<Option<RgbImage>, String> {
        // No partial or failed conversion reaches this point.
        unsafe { self.bytes.set_len(self.expected) };
        if previous.is_some_and(|p| p.dimensions() == size && p.as_raw() == &self.bytes) {
            self.bytes.clear();
            return Ok(None);
        }
        RgbImage::from_raw(size.0, size.1, std::mem::take(&mut self.bytes))
            .map(Some)
            .ok_or_else(|| STOPPED.into())
    }
}

pub(super) struct Host {
    handle: NonNull<c_void>,
    watch: bool,
    bounds: Bounds,
    size: (u32, u32),
    pixels: Bounds,
    fps: u8,
    resizing: Option<Instant>,
    scratch: CaptureBuffer,
    point: (f64, f64),
    buttons: [bool; 3],
    keys: [bool; 128],
    click: Option<(u8, (f64, f64), Instant)>,
    clicks: i32,
}

impl Host {
    pub(super) fn new(watch: bool, ceiling: (u32, u32), fps: u8) -> Result<Self, String> {
        match unsafe { lp_mac_permissions(watch) } {
            0 => {}
            1 => return Err(RECORD.into()),
            2 => return Err(CONTROL.into()),
            _ => return Err("作为被控端需要 macOS 12.3 或更高版本".into()),
        }
        let display = unsafe { CGMainDisplayID() };
        let bounds = unsafe { CGDisplayBounds(display) };
        // Use physical pixels for transmission. Mouse coordinates remain in
        // global logical points, including on scaled Retina displays.
        bounds.frame_size(ceiling).ok_or(STOPPED)?;
        let (mut width, mut height) = (0, 0);
        unsafe {
            lp_mac_pixels(display, &mut width, &mut height);
        }
        let pixels = if width >= 2 && height >= 2 {
            Bounds {
                width: f64::from(width),
                height: f64::from(height),
                ..bounds
            }
        } else {
            bounds
        };
        let size = pixels.frame_size(ceiling).ok_or(STOPPED)?;
        // The retained output is released in Drop, even on timeout/disconnect.
        let handle =
            NonNull::new(unsafe { lp_mac_open(display, size.0, size.1, fps) }).ok_or(STOPPED)?;
        Ok(Self {
            handle,
            watch,
            bounds,
            size,
            pixels,
            fps,
            resizing: None,
            scratch: CaptureBuffer::default(),
            point: (0., 0.),
            buttons: [false; 3],
            keys: [false; 128],
            click: None,
            clicks: 1,
        })
    }

    pub(super) fn source_size(&self) -> Option<(u32, u32)> {
        Some((self.pixels.width as u32, self.pixels.height as u32))
    }

    pub(super) fn frame(
        &mut self,
        ceiling: (u32, u32),
        fps: u8,
        previous: Option<&RgbImage>,
    ) -> Result<Option<RgbImage>, String> {
        let size = self.pixels.frame_size(ceiling).ok_or(STOPPED)?;
        if self.size != size || self.fps != fps {
            // ScreenCaptureKit reconfigures asynchronously. Keep servicing input
            // while old dimensions drain from the output queue.
            if !unsafe { lp_mac_configure(self.handle.as_ptr(), size.0, size.1, fps) } {
                return Err(STOPPED.into());
            }
            if self.size != size {
                self.size = size;
                self.scratch = CaptureBuffer::default();
                self.resizing = Some(Instant::now());
            }
            self.fps = fps;
        }
        self.scratch.expected = size.0 as usize * size.1 as usize * 3;
        // SAFETY: the native function never retains the context or its
        // output pointer. Only status 1 indicates a complete RGB conversion.
        match unsafe {
            lp_mac_read(
                self.handle.as_ptr(),
                std::ptr::from_mut(&mut self.scratch).cast(),
                CaptureBuffer::acquire,
                previous.is_none(),
            )
        } {
            1 => {
                self.resizing = None;
                unsafe { self.scratch.complete(size, previous) }
            }
            2 => Ok(None),
            0 if self
                .resizing
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3)) =>
            {
                Ok(None)
            }
            _ => Err(STOPPED.into()),
        }
    }

    pub(super) fn input(&mut self, event: &Input) -> Result<(), String> {
        if self.watch {
            return Err("观看模式不允许操作".into());
        }
        if !unsafe { lp_mac_can_control(self.handle.as_ptr()) } {
            return Err(CONTROL.into());
        }
        let ok = match *event {
            Input::Move { x, y } => {
                self.point = self.bounds.point(x, y);
                match self.buttons.iter().position(|&held| held) {
                    Some(button) => self.pointer(button as u8, 2, 0),
                    None => self.pointer(0, 3, 0),
                }
            }
            Input::Button { x, y, button, down } if button < 3 => {
                let index = usize::from(button);
                if self.buttons[index] == down {
                    return Ok(());
                }
                self.point = self.bounds.point(x, y);
                if down {
                    self.clicks = if self.click.take().is_some_and(|(last, (a, b), at)| {
                        button == last
                            && at.elapsed() < Duration::from_millis(500)
                            && (a - self.point.0).abs() < 4.
                            && (b - self.point.1).abs() < 4.
                    }) {
                        2
                    } else {
                        self.click = Some((button, self.point, Instant::now()));
                        1
                    };
                }
                let ok = self.pointer(button, u8::from(down), 0);
                if ok {
                    self.buttons[index] = down;
                }
                ok
            }
            Input::Scroll { x, y, delta } if delta != 0 => {
                self.point = self.bounds.point(x, y);
                self.pointer(0, 3, i32::from(delta.clamp(-10, 10)))
            }
            Input::Key { ref key, down } => {
                let Some(code) = key_code(key) else {
                    return Ok(());
                };
                self.key(code, down)
            }
            Input::Release => self.release(),
            _ => return Ok(()),
        };
        ok.then_some(()).ok_or_else(|| INPUT_FAILED.into())
    }

    fn flags(&self) -> u64 {
        // kCGEventFlagMaskShift, Control, Alternate and Command.
        (u64::from(self.keys[56]) << 17)
            | (u64::from(self.keys[59]) << 18)
            | (u64::from(self.keys[58]) << 19)
            | (u64::from(self.keys[55]) << 20)
    }

    fn key(&mut self, code: u16, down: bool) -> bool {
        let index = usize::from(code);
        let held = self.keys[index];
        if !held && !down {
            return true;
        }
        self.keys[index] = down;
        if unsafe { lp_mac_key(code, down, self.flags()) } {
            true
        } else {
            self.keys[index] = held;
            false
        }
    }

    fn pointer(&self, button: u8, action: u8, delta: i32) -> bool {
        unsafe {
            lp_mac_pointer(
                self.point.0,
                self.point.1,
                button,
                action,
                delta,
                self.clicks,
                self.flags(),
            )
        }
    }

    fn release(&mut self) -> bool {
        let mut ok = true;
        self.click = None;
        for index in 0..self.buttons.len() {
            if self.buttons[index] {
                self.buttons[index] = !self.pointer(index as u8, 0, 0);
                ok &= !self.buttons[index];
            }
        }
        for index in 0..self.keys.len() {
            if self.keys[index] {
                ok &= self.key(index as u16, false);
            }
        }
        ok
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // Best effort only for keys/buttons pressed by this connection.
        if !self.release() {
            eprintln!("{INPUT_FAILED}");
        }
        unsafe { lp_mac_close(self.handle.as_ptr()) };
    }
}

// macOS virtual keycodes for ANSI physical keys. Modifiers travel separately.
fn key_code(key: &str) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6,
    ];
    const NUMBERS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    if let [c] = *key.as_bytes() {
        if c.is_ascii_lowercase() {
            return Some(LETTERS[(c - b'a') as usize]);
        }
        if c.is_ascii_digit() {
            return Some(NUMBERS[(c - b'0') as usize]);
        }
    }
    Some(match key {
        "=" => 24,
        "-" => 27,
        "]" => 30,
        "[" => 33,
        "enter" => 36,
        "'" => 39,
        ";" => 41,
        "\\" => 42,
        "," => 43,
        "/" => 44,
        "." => 47,
        "tab" => 48,
        "space" => 49,
        "\x60" => 50,
        "backspace" => 51,
        "escape" => 53,
        "meta" => 55,
        "shift" => 56,
        "alt" => 58,
        "control" => 59,
        "f1" => 122,
        "f2" => 120,
        "f3" => 99,
        "f4" => 118,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f8" => 100,
        "f9" => 101,
        "f10" => 109,
        "f11" => 103,
        "f12" => 111,
        "insert" => 114,
        "home" => 115,
        "pageup" => 116,
        "delete" => 117,
        "end" => 119,
        "pagedown" => 121,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_lazy_checked_and_reusable_after_repeated_samples() {
        let mut output = CaptureBuffer {
            expected: 12,
            ..Default::default()
        };
        let acquire = |output: &mut CaptureBuffer, length| unsafe {
            CaptureBuffer::acquire(std::ptr::from_mut(output).cast(), length)
        };
        assert!(acquire(&mut output, 15).is_null());
        assert_eq!(output.bytes.capacity(), 0);

        let previous = RgbImage::new(2, 2);
        let first = acquire(&mut output, 12);
        assert!(!first.is_null());
        // Simulate a failed conversion. No partial data is visible to Rust.
        unsafe { first.write_bytes(12, 5) };
        assert!(output.bytes.is_empty());
        let duplicate = acquire(&mut output, 12);
        assert_eq!(duplicate, first);
        unsafe { duplicate.write_bytes(0, 12) };
        let frame = unsafe { output.complete((2, 2), Some(&previous)) }.unwrap();
        assert!(frame.is_none());

        let changed = acquire(&mut output, 12);
        assert_eq!(changed, first);
        unsafe { changed.write_bytes(47, 12) };
        let frame = unsafe { output.complete((2, 2), Some(&previous)) }
            .unwrap()
            .unwrap();
        assert_eq!(frame.as_ptr(), changed.cast_const());
        assert_eq!(frame.as_raw(), &[47; 12]);
        assert_eq!(output.bytes.capacity(), 0);
    }

    #[test]
    fn retina_coordinates_use_logical_points_and_fit_stream() {
        let bounds = Bounds {
            x: 0.,
            y: 0.,
            width: 1920.,
            height: 1080.,
        };
        assert_eq!(bounds.frame_size((3840, 2160)), Some((1920, 1080)));
        assert_eq!(bounds.frame_size((1920, 1080)), Some((1920, 1080)));
        let retina = Bounds {
            width: 3840.,
            height: 2160.,
            ..bounds
        };
        assert_eq!(retina.frame_size((1920, 1080)), Some((1920, 1080)));
        assert_eq!(bounds.frame_size((1600, 1000)), Some((1600, 900)));
        assert_eq!(bounds.point(0, 0), (0., 0.));
        assert_eq!(bounds.point(65535, 65535), (1919., 1079.));
        assert_eq!(
            Bounds {
                width: 0.,
                ..bounds
            }
            .frame_size((1600, 1000)),
            None
        );
        assert_eq!(
            Bounds {
                width: 1080.,
                height: 1920.,
                ..bounds
            }
            .frame_size((1600, 1000)),
            Some((562, 1000))
        );
    }

    #[test]
    fn only_known_key_names_map_to_physical_keys() {
        assert_eq!(key_code("z"), Some(6));
        assert_eq!(key_code("\\"), Some(42));
        assert_eq!(key_code("meta"), Some(55));
        assert_eq!(key_code("shift"), Some(56));
        assert_eq!(key_code("control"), Some(59));
        assert_eq!(key_code("alt"), Some(58));
        assert_eq!(key_code("f12"), Some(111));
        assert_eq!(key_code("f13"), None);
        assert_eq!(key_code(""), None);
        assert_eq!(key_code("¥"), None);
    }
}
