//! The live grant owns the primary desktop or one explicitly leased output.
//! Capture never switches desktops or changes privileges.
mod duplication;
mod extended;
mod rows;
mod scale;
use super::Input;
use crate::second_display::ScreenLease;
use duplication::{Sample, Stream};
use image::RgbImage;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::{
    Graphics::Gdi::*,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{
            CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo,
            GetSystemMetrics, HCURSOR, ICONINFO, SM_CXCURSOR, SM_CXSCREEN, SM_CYCURSOR,
            SM_CYSCREEN, WHEEL_DELTA,
        },
    },
};

const CAPTURE_ERROR: &str = "无法读取主显示器，请确认屏幕已连接且桌面已解锁";
const INPUT_ERROR: &str = "Windows 未接受操作，请检查当前窗口的权限";

pub(super) struct Host {
    watch: bool,
    pressed: Vec<VIRTUAL_KEY>,
    surface: Option<Surface>,
    primary: Option<Primary>,
    display: Option<ScreenLease>,
}

impl Host {
    pub(super) fn new(watch: bool, display: Option<ScreenLease>) -> Self {
        Self {
            watch,
            pressed: Vec::new(),
            surface: None,
            primary: None,
            display,
        }
    }

    pub(super) fn source_size(&self) -> Option<(u32, u32)> {
        if let Some(lease) = &self.display {
            let screen = lease.screen();
            return Some((screen.width as u32, screen.height as u32));
        }
        self.primary
            .as_ref()
            .map(|p| (p.physical.0 as u32, p.physical.1 as u32))
    }

    pub(super) fn frame(
        &mut self,
        ceiling: (u32, u32),
        repair: bool,
        mut previous: Option<&mut Arc<RgbImage>>,
    ) -> Result<Option<RgbImage>, String> {
        if let Some(lease) = &self.display {
            return extended::frame(lease, &mut self.surface, ceiling, previous);
        }
        duplication::check_desktop()?;
        let screen = Screen::acquire()?;
        let source = self.primary.as_ref().map(|p| p.physical);
        let (w, h) = dimensions(&mut self.primary)?;
        let (width, height) = fit(w, h, ceiling);
        // A display mode switch can keep the same downscaled dimensions.
        // Send the new source geometry even if all its pixels match.
        if source != Some((w, h)) {
            previous = None;
            self.surface = None;
        }
        if self
            .surface
            .as_ref()
            .is_none_or(|s| s.size != (width, height))
        {
            self.surface = None;
            let mut surface = Surface::capture(screen.dc, (w, h), (width, height))?;
            if surface.dib_size == (w, h) {
                surface.stream = Stream::open((w, h))?;
            }
            self.surface = Some(surface);
        }
        let surface = self.surface.as_mut().ok_or(CAPTURE_ERROR)?;
        // A periodic repair needs fresh pixels even on a DXGI timeout.
        // Keep the old RGB for comparison so an unchanged GDI probe does
        // not masquerade as a desktop update.
        let sample = surface.sample(repair || previous.is_none())?;
        let frame = match surface.grab(screen.dc, w, h, previous.as_deref_mut(), sample) {
            Ok(frame) => frame,
            // A driver/display reset may invalidate the memory DC independently
            // of the logical dimensions. Recreate it once before reporting loss.
            Err(_) => {
                self.surface = None;
                let mut replacement = Surface::new(screen.dc, width, height)?;
                let frame = replacement.grab(screen.dc, w, h, previous, Sample::Gdi)?;
                self.surface = Some(replacement);
                frame
            }
        };
        duplication::check_desktop()?;
        Ok(frame)
    }

    pub(super) fn input(&mut self, event: &Input) -> Result<(), String> {
        if self.watch || self.display.is_some() {
            return Ok(());
        }
        match *event {
            Input::Move { x, y } => send(pointer(x, y, MOUSE_EVENT_FLAGS::default(), 0)),
            Input::Scroll { x, y, delta } if (1..=10).contains(&delta.unsigned_abs()) => {
                let ticks = i32::from(delta) * WHEEL_DELTA as i32;
                send(pointer(x, y, MOUSEEVENTF_WHEEL, ticks as u32))
            }
            Input::Button { x, y, button, down } => {
                let Some(&key) = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].get(button as usize) else {
                    return Ok(());
                };
                self.change(key, down, Some((x, y)))
            }
            Input::Key { ref key, down } => {
                let Some(key) = virtual_key(key) else {
                    return Ok(());
                };
                self.change(key, down, None)
            }
            Input::Text { ref text } => {
                let Some(events) = unicode_events(text) else {
                    return Ok(());
                };
                let sent = unsafe { SendInput(&events, size_of::<INPUT>() as i32) } as usize;
                if sent == events.len() {
                    return Ok(());
                }
                // Release an unmatched packet key without replaying any text.
                if sent % 2 == 1
                    && let Some(up) = events.get(sent)
                {
                    send(*up)?;
                }
                Err(INPUT_ERROR.into())
            }
            Input::Release => self.release(),
            Input::Scroll { .. } => Ok(()),
        }
    }

    fn change(
        &mut self,
        key: VIRTUAL_KEY,
        down: bool,
        point: Option<(u16, u16)>,
    ) -> Result<(), String> {
        let held = self.pressed.contains(&key);
        if !down && !held {
            return Ok(());
        }
        if down
            && [VK_CONTROL, VK_MENU, VK_DELETE]
                .iter()
                .all(|k| *k == key || self.pressed.contains(k))
        {
            return Ok(());
        }
        send(transition(key, down, point))?;
        if down && !held {
            self.pressed.push(key);
        } else if !down {
            self.pressed.retain(|k| *k != key);
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), String> {
        // Only release this session's own presses. Keep failed releases for
        // one last attempt on Drop if the active window rejected the event.
        self.pressed.reverse();
        self.pressed
            .retain(|&key| send(transition(key, false, None)).is_err());
        if self.pressed.is_empty() {
            Ok(())
        } else {
            Err(INPUT_ERROR.into())
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

struct Primary {
    metrics: (i32, i32),
    physical: (i32, i32),
    checked: Instant,
}

// EnumDisplaySettingsW returns physical display pixels even when the GUI
// is scaled. Avoid enumerating modes on every frame. Refresh immediately
// on a metrics change and periodically for a same-logical-size DPI switch.
fn dimensions(cached: &mut Option<Primary>) -> Result<(i32, i32), String> {
    let metrics = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if let Some(last) = cached
        && last.metrics == metrics
        && last.checked.elapsed() < Duration::from_secs(1)
    {
        return Ok(last.physical);
    }
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode).as_bool() };
    let physical = primary_size(metrics, ok.then_some((mode.dmPelsWidth, mode.dmPelsHeight)))?;
    *cached = Some(Primary {
        metrics,
        physical,
        checked: Instant::now(),
    });
    Ok(physical)
}

fn primary_size(metrics: (i32, i32), mode: Option<(u32, u32)>) -> Result<(i32, i32), String> {
    if metrics.0 <= 0 || metrics.1 <= 0 {
        return Err(CAPTURE_ERROR.into());
    }
    if let Some((width, height)) = mode
        && let (Ok(w), Ok(h)) = (i32::try_from(width), i32::try_from(height))
        && w > 0
        && h > 0
    {
        return Ok((w, h));
    }
    Ok(metrics)
}

fn fit(w: i32, h: i32, ceiling: (u32, u32)) -> (i32, i32) {
    let scale = (f64::from(ceiling.0) / f64::from(w))
        .min(f64::from(ceiling.1) / f64::from(h))
        .min(1.0);
    // NV12 needs even dimensions. Scale the entire visible area, rounding
    // down only the odd axis, without exceeding the source or the ceiling.
    let scaled = |n| ((f64::from(n) * scale).round() as i32 & !1).max(1);
    (scaled(w), scaled(h))
}

// The screen DC must be released on its acquiring thread. Never keep it
// across frames since display changes can also invalidate it.
#[derive(Default)]
struct Screen {
    prior: DPI_AWARENESS_CONTEXT,
    dc: HDC,
    created: bool,
}

impl Screen {
    fn per_monitor() -> Result<Self, String> {
        let screen = Self {
            prior: unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            },
            ..Default::default()
        };
        if screen.prior.0.is_null() {
            return Err(CAPTURE_ERROR.into());
        }
        Ok(screen)
    }

    fn acquire() -> Result<Self, String> {
        let mut screen = Self::per_monitor()?;
        screen.dc = unsafe { GetDC(None) };
        if screen.dc.is_invalid() {
            return Err(CAPTURE_ERROR.into());
        }
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_invalid() {
                if self.created {
                    let _ = DeleteDC(self.dc);
                } else {
                    ReleaseDC(None, self.dc);
                }
            }
            if !self.prior.0.is_null() {
                SetThreadDpiAwarenessContext(self.prior);
            }
        }
    }
}

// The top-down DIB is private to the capture thread and reusable until a
// size change. It never outlives its DC, including on early allocation errors.
#[derive(Default)]
struct Surface {
    origin: (i32, i32),
    size: (i32, i32),
    dib_size: (i32, i32),
    area: Option<(scale::Scale, Vec<u8>)>,
    memory: HDC,
    bitmap: HBITMAP,
    bits: *mut std::ffi::c_void,
    cursor: Option<CursorMetrics>,
    stream: Option<Stream>,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.memory.is_invalid() {
                let _ = DeleteDC(self.memory);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }
}

impl Surface {
    // Keep the same box filter for DXGI and GDI probes. Alternating it
    // with HALFTONE would turn a still desktop into a stream of edits.
    fn capture(dc: HDC, source: (i32, i32), output: (i32, i32)) -> Result<Self, String> {
        if let Some(filter) = scale::Scale::new(source, output) {
            let len = output.0 as usize * output.1 as usize * 4;
            let mut pixels = Vec::new();
            // A larger DIB or its scratch space can be unavailable under
            // pressure. Retain the original smaller GDI surface in that case.
            if pixels.try_reserve_exact(len).is_ok()
                && let Ok(mut full) = Self::new(dc, source.0, source.1)
            {
                pixels.resize_with(len, u8::default);
                full.size = output;
                full.area = Some((filter, pixels));
                return Ok(full);
            }
        }
        Self::new(dc, output.0, output.1)
    }

    fn new(dc: HDC, width: i32, height: i32) -> Result<Self, String> {
        let mut target = Surface {
            size: (width, height),
            dib_size: (width, height),
            area: None,
            stream: None,
            ..Default::default()
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            target.memory = CreateCompatibleDC(Some(dc));
            if target.memory.is_invalid() {
                return Err(CAPTURE_ERROR.into());
            }
            target.bitmap =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut target.bits, None, 0)
                    .map_err(|_| CAPTURE_ERROR)?;
            if target.bits.is_null() {
                return Err(CAPTURE_ERROR.into());
            }
            // BI_RGB reserves the high byte. Initialize it once before
            // viewing whole pixels, even when a driver only writes BGR.
            target
                .bits
                .cast::<u8>()
                .write_bytes(0, width as usize * height as usize * 4);
            if SelectObject(target.memory, target.bitmap.into()).is_invalid() {
                return Err(CAPTURE_ERROR.into());
            }
            SetStretchBltMode(target.memory, HALFTONE);
            let _ = SetBrushOrgEx(target.memory, 0, 0, None);
        }
        Ok(target)
    }
    fn sample(&mut self, force: bool) -> Result<Sample, String> {
        let Some(stream) = &mut self.stream else {
            return Ok(Sample::Gdi);
        };
        // SAFETY: Unique, initialized 32-bit DIB. The preceding grab
        // completed GdiFlush; no GDI access takes place during the copy.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(
                self.bits.cast::<u8>(),
                self.dib_size.0 as usize * self.dib_size.1 as usize * 4,
            )
        };
        match stream.poll(pixels, force) {
            Ok(sample) => Ok(sample),
            Err(error) => {
                self.stream = None;
                duplication::fallback(error)?;
                Ok(Sample::Gdi)
            }
        }
    }

    fn grab(
        &mut self,
        dc: HDC,
        w: i32,
        h: i32,
        previous: Option<&mut Arc<RgbImage>>,
        sample: Sample,
    ) -> Result<Option<RgbImage>, String> {
        if sample == Sample::Idle {
            return Ok(None);
        }
        let (width, height) = self.dib_size;
        let memory = self.memory;
        let bits = self.bits;
        // SAFETY: The top-down 32-bit DIB has no row padding. Read only
        // complete pixels after a successful blit and flush, while still alive.
        unsafe {
            if sample == Sample::Gdi && (width, height) == (w, h) {
                BitBlt(
                    memory,
                    0,
                    0,
                    width,
                    height,
                    Some(dc),
                    0,
                    0,
                    SRCCOPY | CAPTUREBLT,
                )
                .map_err(|_| CAPTURE_ERROR)?;
            } else if sample == Sample::Gdi
                && !StretchBlt(
                    memory,
                    0,
                    0,
                    width,
                    height,
                    Some(dc),
                    0,
                    0,
                    w,
                    h,
                    SRCCOPY | CAPTUREBLT,
                )
                .as_bool()
            {
                return Err(CAPTURE_ERROR.into());
            }
            let drawn = if sample != Sample::Composited {
                draw_cursor(memory, self.origin, (w, h), self.dib_size, &mut self.cursor)
            } else {
                None
            };
            if !GdiFlush().as_bool() {
                return Err(CAPTURE_ERROR.into());
            }
            let stride = width as usize * 4;
            let lines = std::slice::from_raw_parts(bits.cast::<u8>(), stride * height as usize)
                .chunks_exact(stride);
            // Composite the cursor at the DIB size first. Scale it with
            // the background so its hotspot follows exactly the same grid.
            let lines = if let Some((filter, pixels)) = &mut self.area {
                if !filter.write(lines, pixels) {
                    return Err(CAPTURE_ERROR.into());
                }
                pixels.chunks_exact(self.size.0 as usize * 4)
            } else {
                lines
            };
            let frame = rows::convert((self.size.0 as u32, self.size.1 as u32), lines, previous);
            if sample == Sample::Gdi
                && let Some(stream) = &mut self.stream
            {
                stream.probed(frame.is_some(), drawn);
            }
            Ok(frame)
        }
    }
}

// Keep the image origin and hotspot on the same scale, including at
// fractional desktop scales. Cursor bitmaps may differ from system defaults.
fn cursor_axis(pos: i32, hotspot: u32, extent: i32, src: i32, dst: i32) -> (i32, i32) {
    let scaled = |n: i64| ((n * i64::from(dst) + i64::from(src) / 2) / i64::from(src)) as i32;
    let origin = scaled(i64::from(pos)).min(dst - 1) - scaled(i64::from(hotspot));
    (origin, scaled(i64::from(extent)).max(1))
}

// GetIconInfo creates one or two new GDI bitmaps per call. Cache just the
// geometry for a short interval. Use the live cursor for every actual draw.
#[derive(Clone, Copy)]
struct CursorMetrics {
    key: HCURSOR,
    checked: Instant,
    hotspot: (u32, u32),
    size: (i32, i32),
}

impl CursorMetrics {
    fn current(&self, key: HCURSOR, now: Instant) -> bool {
        self.key == key && now.duration_since(self.checked) < Duration::from_millis(250)
    }

    fn read(key: HCURSOR, checked: Instant) -> Option<Self> {
        let mut info = ICONINFO::default();
        // SAFETY: the queried cursor is borrowed and the two allocated
        // bitmaps are released here, even if querying their size fails.
        unsafe {
            GetIconInfo(key.into(), &mut info).ok()?;
            let mut shape = BITMAP::default();
            let mono = info.hbmColor.is_invalid();
            let bitmap = if mono { info.hbmMask } else { info.hbmColor };
            let actual = !bitmap.is_invalid()
                && GetObjectW(
                    bitmap.into(),
                    size_of::<BITMAP>() as i32,
                    Some((&raw mut shape).cast()),
                ) > 0;
            // A monochrome icon stores both AND and XOR masks vertically.
            let (cw, ch) = if actual && shape.bmWidth > 0 && shape.bmHeight > 0 {
                (
                    shape.bmWidth,
                    if mono {
                        shape.bmHeight / 2
                    } else {
                        shape.bmHeight
                    },
                )
            } else {
                (GetSystemMetrics(SM_CXCURSOR), GetSystemMetrics(SM_CYCURSOR))
            };
            for bitmap in [info.hbmMask, info.hbmColor] {
                if !bitmap.is_invalid() {
                    let _ = DeleteObject(bitmap.into());
                }
            }
            Some(Self {
                key,
                checked,
                hotspot: (info.xHotspot, info.yHotspot),
                size: (cw, ch),
            })
        }
    }
}

fn current_cursor() -> Option<CURSORINFO> {
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: A correctly sized caller-owned buffer, while the capture
    // thread has the same per-monitor DPI awareness as the blit.
    unsafe { GetCursorInfo(&mut cursor) }.ok()?;
    Some(cursor)
}

fn local_point((x, y): (i32, i32), origin: (i32, i32), (w, h): (i32, i32)) -> Option<(i32, i32)> {
    let x = x.checked_sub(origin.0)?;
    let y = y.checked_sub(origin.1)?;
    ((0..w).contains(&x) && (0..h).contains(&y)).then_some((x, y))
}

fn draw_cursor(
    dc: HDC,
    origin: (i32, i32),
    (w, h): (i32, i32),
    (width, height): (i32, i32),
    cached: &mut Option<CursorMetrics>,
) -> Option<CURSORINFO> {
    let Some(cursor) = current_cursor() else {
        *cached = None;
        return None;
    };
    let p = cursor.ptScreenPos;
    let Some((x, y)) =
        local_point((p.x, p.y), origin, (w, h)).filter(|_| cursor.flags == CURSOR_SHOWING)
    else {
        *cached = None;
        return Some(cursor);
    };
    let now = Instant::now();
    if cached
        .as_ref()
        .is_none_or(|m| !m.current(cursor.hCursor, now))
    {
        *cached = CursorMetrics::read(cursor.hCursor, now);
    }
    if let Some(m) = cached {
        let (left, cw) = cursor_axis(x, m.hotspot.0, m.size.0, w, width);
        let (top, ch) = cursor_axis(y, m.hotspot.1, m.size.1, h, height);
        if unsafe {
            DrawIconEx(
                dc,
                left,
                top,
                cursor.hCursor.into(),
                cw,
                ch,
                0,
                None,
                DI_NORMAL,
            )
        }
        .is_ok()
        {
            return Some(cursor);
        }
        *cached = None;
    }
    None
}

fn send(input: INPUT) -> Result<(), String> {
    if unsafe { SendInput(&[input], size_of::<INPUT>() as i32) } == 1 {
        Ok(())
    } else {
        Err(INPUT_ERROR.into())
    }
}

// Send the committed text as one UTF-16 batch. This avoids both keyboard
// layout translation and touching either device's clipboard.
fn unicode_events(text: &str) -> Option<Vec<INPUT>> {
    if !super::mobile::valid_text(text) {
        return None;
    }
    let mut events = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            events.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: unit,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }
    }
    Some(events)
}

fn pointer(x: u16, y: u16, flags: MOUSE_EVENT_FLAGS, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: i32::from(x),
                dy: i32::from(y),
                mouseData: data,
                dwFlags: flags | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    }
}

fn transition(key: VIRTUAL_KEY, down: bool, point: Option<(u16, u16)>) -> INPUT {
    let button = match key {
        VK_LBUTTON => Some((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)),
        VK_RBUTTON => Some((MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)),
        VK_MBUTTON => Some((MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP)),
        _ => None,
    };
    if let Some((press, release)) = button {
        let flags = if down { press } else { release };
        if let Some((x, y)) = point {
            return pointer(x, y, flags, 0);
        }
        return INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
    }
    let mut flags = KEYBD_EVENT_FLAGS::default();
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    if matches!(
        key,
        VK_LWIN
            | VK_INSERT
            | VK_DELETE
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_UP
            | VK_DOWN
            | VK_LEFT
            | VK_RIGHT
    ) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                // Chromium derives KeyboardEvent.code from the scan code.
                // Keep VK dispatch and encode the extended prefix in dwFlags.
                wScan: unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as u16,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn virtual_key(key: &str) -> Option<VIRTUAL_KEY> {
    Some(match key {
        "enter" => VK_RETURN,
        "space" => VK_SPACE,
        "backspace" => VK_BACK,
        "tab" => VK_TAB,
        "escape" => VK_ESCAPE,
        "delete" => VK_DELETE,
        "insert" => VK_INSERT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "shift" => VK_SHIFT,
        "control" => VK_CONTROL,
        "alt" => VK_MENU,
        "meta" => VK_LWIN,
        "-" => VK_OEM_MINUS,
        "=" => VK_OEM_PLUS,
        "," => VK_OEM_COMMA,
        "." => VK_OEM_PERIOD,
        ";" => VK_OEM_1,
        "/" => VK_OEM_2,
        "`" => VK_OEM_3,
        "[" => VK_OEM_4,
        "\\" => VK_OEM_5,
        "]" => VK_OEM_6,
        "'" => VK_OEM_7,
        _ => match key.as_bytes() {
            [c @ (b'a'..=b'z' | b'0'..=b'9')] => VIRTUAL_KEY(u16::from(c.to_ascii_uppercase())),
            [b'f', n @ b'1'..=b'9'] => VIRTUAL_KEY(VK_F1.0 + u16::from(n - b'1')),
            [b'f', b'1', n @ b'0'..=b'2'] => VIRTUAL_KEY(VK_F10.0 + u16::from(n - b'0')),
            _ => return None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_primary_uses_physical_mode_and_never_invents_pixels() {
        for logical in [(1536, 864), (1280, 720), (960, 540)] {
            let (w, h) = primary_size(logical, Some((1920, 1080))).unwrap();
            assert_eq!(fit(w, h, (1920, 1080)), (1920, 1080));
            assert_eq!(fit(w, h, (1600, 1000)), (1600, 900));
        }
        assert_eq!(primary_size((1366, 768), None).unwrap(), (1366, 768));
        assert_eq!(
            primary_size((1366, 768), Some((0, 0))).unwrap(),
            (1366, 768)
        );
        assert!(primary_size((0, 0), Some((1920, 1080))).is_err());
    }

    #[test]
    fn scaled_cursor_follows_hotspot_through_edges_and_fractional_fit() {
        assert_eq!(cursor_axis(0, 8, 48, 1920, 1280), (-5, 32));
        assert_eq!(cursor_axis(1919, 0, 32, 1920, 960), (959, 16));
        assert_eq!(cursor_axis(900, 12, 48, 1920, 1280), (592, 32));
        assert_eq!(cursor_axis(71, 7, 64, 1920, 1920), (64, 64));
    }

    #[test]
    fn primary_monitor_fits_without_upscaling() {
        assert_eq!(fit(3840, 2160, (1920, 1080)), (1920, 1080));
        assert_eq!(fit(3840, 2160, (3840, 2160)), (3840, 2160));
        assert_eq!(fit(3840, 2160, (1600, 1000)), (1600, 900));
        assert_eq!(fit(1080, 1920, (1600, 1000)), (562, 1000));
        assert_eq!(fit(1366, 768, (1600, 1000)), (1366, 768));
    }

    #[test]
    fn capture_fits_even_nv12_sizes_without_clipping_desktop_edges() {
        for ((w, h), ceiling, expected) in [
            ((3840, 1600), (2560, 1440), (2560, 1066)),
            ((1080, 1920), (1280, 720), (404, 720)),
            ((1919, 1079), (1920, 1080), (1918, 1078)),
        ] {
            let (width, height) = fit(w, h, ceiling);
            assert_eq!((width, height), expected);
            assert_eq!(cursor_axis(w - 1, 0, 32, w, width).0, width - 1);
            assert_eq!(cursor_axis(h - 1, 0, 32, h, height).0, height - 1);
        }
    }

    #[test]
    fn cursor_measurements_expire_and_follow_changes_in_shape() {
        let start = Instant::now();
        let shape = CursorMetrics {
            key: HCURSOR::default(),
            checked: start,
            hotspot: (1, 2),
            size: (32, 32),
        };
        assert!(shape.current(shape.key, start));
        assert!(!shape.current(HCURSOR(std::ptr::dangling_mut()), start));
        assert!(!shape.current(shape.key, start + Duration::from_millis(250)));
    }

    #[test]
    fn keyboard_allows_only_named_keys_and_printable_positions() {
        assert_eq!(virtual_key("q"), Some(VK_Q));
        assert_eq!(virtual_key("f12"), Some(VK_F12));
        assert_eq!(virtual_key("f13"), None);
        assert_eq!(virtual_key("ctrl+alt+delete"), None);
        let release = transition(VK_LEFT, false, None);
        assert_eq!(release.r#type, INPUT_KEYBOARD);
        assert_eq!(
            unsafe { release.Anonymous.ki.dwFlags },
            KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
        );
    }

    #[test]
    fn mobile_text_uses_paired_utf16_packets_and_rejects_control_keys() {
        let text = "资料🧭+";
        let events = unicode_events(text).unwrap();
        assert_eq!(events.len(), text.encode_utf16().count() * 2);
        for (pair, unit) in events.chunks_exact(2).zip(text.encode_utf16()) {
            for input in pair {
                assert_eq!(input.r#type, INPUT_KEYBOARD);
                let key = unsafe { input.Anonymous.ki };
                assert_eq!((key.wVk, key.wScan), (VIRTUAL_KEY(0), unit));
            }
            assert_eq!(unsafe { pair[0].Anonymous.ki.dwFlags }, KEYEVENTF_UNICODE);
            assert_eq!(
                unsafe { pair[1].Anonymous.ki.dwFlags },
                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
            );
        }
        assert!(unicode_events("回车\r").is_none());
        assert!(unicode_events("\t").is_none());
    }

    #[test]
    fn digit_key_events_keep_the_virtual_key_and_report_a_scan_code() {
        let key = virtual_key("1").unwrap();
        let down = unsafe { transition(key, true, None).Anonymous.ki };
        let up = unsafe { transition(key, false, None).Anonymous.ki };
        assert_eq!((down.wVk, down.wScan), (VK_1, 0x02));
        assert_eq!((up.wVk, up.wScan), (VK_1, 0x02));
        assert_eq!(down.dwFlags, KEYBD_EVENT_FLAGS::default());
        assert_eq!(up.dwFlags, KEYEVENTF_KEYUP);
    }

    #[test]
    fn pointer_targets_primary_and_teardown_does_not_move_it() {
        let press = transition(VK_RBUTTON, true, Some((0, u16::MAX)));
        assert_eq!(press.r#type, INPUT_MOUSE);
        let mouse = unsafe { press.Anonymous.mi };
        assert_eq!((mouse.dx, mouse.dy), (0, 65535));
        assert_eq!(
            mouse.dwFlags,
            MOUSEEVENTF_RIGHTDOWN | MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE
        );
        let release = transition(VK_RBUTTON, false, None);
        assert_eq!(release.r#type, INPUT_MOUSE);
        assert_eq!(unsafe { release.Anonymous.mi.dwFlags }, MOUSEEVENTF_RIGHTUP);
    }
}
