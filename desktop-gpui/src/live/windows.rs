//! Primary monitor only. The live session owns this host for the duration of
//! the user's grant. Capture never switches desktops or changes privileges.
use super::Input;
use image::RgbImage;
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
            GetSystemMetrics, ICONINFO, SM_CXCURSOR, SM_CXSCREEN, SM_CYCURSOR, SM_CYSCREEN,
            WHEEL_DELTA,
        },
    },
};

const CAPTURE_ERROR: &str = "无法读取主显示器，请确认屏幕已连接且桌面已解锁";
const INPUT_ERROR: &str = "Windows 未接受操作，请检查当前窗口的权限";

pub(super) struct Host {
    watch: bool,
    pressed: Vec<VIRTUAL_KEY>,
}

impl Host {
    pub(super) fn new(watch: bool) -> Result<Self, String> {
        dimensions()?;
        Ok(Self {
            watch,
            pressed: Vec::new(),
        })
    }

    pub(super) fn frame(&mut self) -> Result<RgbImage, String> {
        capture()
    }

    pub(super) fn input(&mut self, event: &Input) -> Result<(), String> {
        if self.watch {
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

fn dimensions() -> Result<(i32, i32), String> {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if w <= 0 || h <= 0 {
        return Err(CAPTURE_ERROR.into());
    }
    Ok((w, h))
}

fn fit(w: i32, h: i32) -> (i32, i32) {
    let scale = (1600.0 / f64::from(w)).min(1000.0 / f64::from(h)).min(1.0);
    let scaled = |n| ((f64::from(n) * scale).round() as i32).max(1);
    (scaled(w), scaled(h))
}

// The screen DC must be released on its acquiring thread. Never keep it
// across frames since display changes can also invalidate it.
#[derive(Default)]
struct Capture {
    prior: DPI_AWARENESS_CONTEXT,
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            // Destroy the private DC first to deselect the bitmap.
            if !self.memory.is_invalid() {
                let _ = DeleteDC(self.memory);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
            if !self.screen.is_invalid() {
                ReleaseDC(None, self.screen);
            }
            // DPI_AWARENESS_CONTEXT_UNAWARE (-1) is a valid pseudo-handle.
            if !self.prior.0.is_null() {
                SetThreadDpiAwarenessContext(self.prior);
            }
        }
    }
}

fn capture() -> Result<RgbImage, String> {
    let mut target = Capture {
        prior: unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) },
        ..Default::default()
    };
    if target.prior.0.is_null() {
        return Err(CAPTURE_ERROR.into());
    }
    let (w, h) = dimensions()?;
    let (width, height) = fit(w, h);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: A top-down 24-bit DIB has height rows aligned to four bytes.
    // Only read complete pixels after a successful copy and GdiFlush, while
    // the DIB is still alive. Never read the trailing padding in a row.
    unsafe {
        target.screen = GetDC(None);
        if target.screen.is_invalid() {
            return Err(CAPTURE_ERROR.into());
        }
        target.memory = CreateCompatibleDC(Some(target.screen));
        let memory = target.memory;
        if memory.is_invalid() {
            return Err(CAPTURE_ERROR.into());
        }
        let mut bits = std::ptr::null_mut();
        target.bitmap = CreateDIBSection(
            Some(target.screen),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )
        .map_err(|_| CAPTURE_ERROR)?;
        if bits.is_null() || SelectObject(memory, target.bitmap.into()).is_invalid() {
            return Err(CAPTURE_ERROR.into());
        }
        if (width, height) != (w, h) {
            SetStretchBltMode(memory, HALFTONE);
            let _ = SetBrushOrgEx(memory, 0, 0, None);
        }
        if !StretchBlt(
            memory,
            0,
            0,
            width,
            height,
            Some(target.screen),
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
        draw_cursor(memory, w, h, width, height);
        if !GdiFlush().as_bool() {
            return Err(CAPTURE_ERROR.into());
        }
        let mut rgb = RgbImage::new(width as u32, height as u32);
        let row = width as usize * 3;
        let stride = row.next_multiple_of(4);
        for (i, line) in rgb.chunks_exact_mut(row).enumerate() {
            let src = std::slice::from_raw_parts(bits.cast::<u8>().add(i * stride), row);
            for (dst, &[b, g, r]) in line
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<3>().0)
            {
                *dst = [r, g, b];
            }
        }
        Ok(rgb)
    }
}

fn draw_cursor(dc: HDC, w: i32, h: i32, width: i32, height: i32) {
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // Cursor visibility or shape can change while reading it. A missing
    // overlay should not interrupt the desktop.
    unsafe {
        if GetCursorInfo(&mut cursor).is_err() || cursor.flags != CURSOR_SHOWING {
            return;
        }
        let p = cursor.ptScreenPos;
        if !(0..w).contains(&p.x) || !(0..h).contains(&p.y) {
            return;
        }
        let icon = cursor.hCursor.into();
        let mut info = ICONINFO::default();
        if GetIconInfo(icon, &mut info).is_err() {
            return;
        }
        let _ = DrawIconEx(
            dc,
            (p.x - info.xHotspot as i32) * width / w,
            (p.y - info.yHotspot as i32) * height / h,
            icon,
            (GetSystemMetrics(SM_CXCURSOR) * width / w).max(1),
            (GetSystemMetrics(SM_CYCURSOR) * height / h).max(1),
            0,
            None,
            DI_NORMAL,
        );
        for bitmap in [info.hbmMask, info.hbmColor] {
            if !bitmap.is_invalid() {
                let _ = DeleteObject(bitmap.into());
            }
        }
    }
}

fn send(input: INPUT) -> Result<(), String> {
    if unsafe { SendInput(&[input], size_of::<INPUT>() as i32) } == 1 {
        Ok(())
    } else {
        Err(INPUT_ERROR.into())
    }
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
    fn primary_monitor_fits_without_upscaling() {
        assert_eq!(fit(3840, 2160), (1600, 900));
        assert_eq!(fit(1080, 1920), (563, 1000));
        assert_eq!(fit(1366, 768), (1366, 768));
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
