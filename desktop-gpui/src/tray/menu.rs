//! Native menu for keyboard navigation, screen readers and system contrast.
//! Use small alpha bitmaps so every label starts in the same column.
use super::Action;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, Result, w},
};

const ITEMS: [(Action, PCWSTR); 5] = [
    (Action::Show, w!("显示主界面")),
    (Action::Lock, w!("安全锁定")),
    (Action::Help, w!("帮助与反馈")),
    (Action::Updates, w!("检查更新")),
    (Action::Quit, w!("退出")),
];

struct Menu {
    handle: HMENU,
    icons: Vec<HBITMAP>,
}

impl Drop for Menu {
    fn drop(&mut self) {
        // Menus reference, but never release, the bitmaps attached to items.
        unsafe {
            let _ = DestroyMenu(self.handle);
            for icon in self.icons.drain(..) {
                let _ = DeleteObject(icon.into());
            }
        }
    }
}

fn build(dpi: u32, signed_in: bool) -> Result<Menu> {
    // SAFETY: string data is static and Menu owns each bitmap until after
    // DestroyMenu, including early returns while appending menu items.
    unsafe {
        let mut menu = Menu {
            handle: CreatePopupMenu()?,
            icons: Vec::with_capacity(ITEMS.len()),
        };
        for (i, (action, label)) in ITEMS.iter().copied().enumerate() {
            if matches!(action, Action::Updates | Action::Quit) {
                AppendMenuW(menu.handle, MF_SEPARATOR, 0, PCWSTR::null())?;
            }
            let disabled = action == Action::Lock && !signed_in;
            let id = i + 1;
            AppendMenuW(
                menu.handle,
                if disabled { MF_GRAYED } else { MF_STRING },
                id,
                label,
            )?;
            let color = GetSysColor(if disabled {
                COLOR_GRAYTEXT
            } else {
                COLOR_MENUTEXT
            });
            let Ok(icon) = bitmap(action, dpi, color) else {
                continue;
            };
            menu.icons.push(icon);
            let info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_BITMAP,
                hbmpItem: icon,
                ..Default::default()
            };
            SetMenuItemInfoW(menu.handle, id as u32, false, &info)?;
        }
        Ok(menu)
    }
}

pub(super) fn open(hwnd: HWND, mut at: POINT, signed_in: bool) -> Result<Option<Action>> {
    // SAFETY: called synchronously by the hidden window's owner. The menu
    // stays alive until TrackPopupMenu returns a command ID or cancellation.
    unsafe {
        if at.x == -1 && at.y == -1 {
            GetCursorPos(&mut at)?;
        }
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let (mut dpi, mut y) = (96, 96);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y).is_err() {
            dpi = GetDpiForWindow(hwnd);
        }
        let menu = build(dpi, signed_in)?;
        let _ = SetForegroundWindow(hwnd);
        let flags = TPM_RETURNCMD
            | TPM_NONOTIFY
            | TPM_RIGHTBUTTON
            | TPM_RIGHTALIGN
            | TPM_BOTTOMALIGN
            | TPM_WORKAREA;
        let command = TrackPopupMenu(menu.handle, flags, at.x, at.y, None, hwnd, None).0;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        Ok(ITEMS
            .get(command.wrapping_sub(1) as usize)
            .map(|item| item.0))
    }
}

fn bitmap(action: Action, dpi: u32, color: u32) -> Result<HBITMAP> {
    let side = (24 * dpi.clamp(72, 768) + 48) / 96;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: side as i32,
        biHeight: -(side as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut pixels = std::ptr::null_mut();
    // SAFETY: the new top-down 32-bit DIB has exactly side * side BGRA
    // pixels. It is not attached to a menu until all writes are complete.
    let info = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let handle = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0)? };
    let data =
        unsafe { std::slice::from_raw_parts_mut(pixels as *mut u32, (side * side) as usize) };
    let scale = 24.0 / side as f32;
    for (i, pixel) in data.iter_mut().enumerate() {
        let mut count = 0u32;
        for sub in 0..16 {
            let x = i as u32 % side;
            let y = i as u32 / side;
            let px = (x as f32 + (sub % 4) as f32 * 0.25 + 0.125) * scale - 4.;
            let py = (y as f32 + (sub / 4) as f32 * 0.25 + 0.125) * scale - 4.;
            count += ink(action, px, py) as u32;
        }
        let alpha = (count * 255 + 8) / 16;
        let channel = |shift: u32| ((color >> shift) & 255) * alpha / 255;
        *pixel = (alpha << 24) | (channel(0) << 16) | (channel(8) << 8) | channel(16);
    }
    Ok(handle)
}

// 16-unit line icons, supersampled for fractional display scaling.
fn ink(action: Action, x: f32, y: f32) -> bool {
    let line = |a: f32, b: f32, c: f32, d: f32| {
        let (dx, dy) = (c - a, d - b);
        let t = (((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        (x - a - t * dx).powi(2) + (y - b - t * dy).powi(2) < 0.35
    };
    let arc =
        |cx: f32, cy: f32, r: f32| (((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r).abs() < 0.59;
    let rect =
        |a, b, c, d| line(a, b, c, b) || line(c, b, c, d) || line(c, d, a, d) || line(a, d, a, b);
    match action {
        Action::Show => {
            rect(1.5, 2.5, 14.5, 11.5) || line(8., 11.5, 8., 14.) || line(5., 14., 11., 14.)
        }
        Action::Lock => {
            rect(2.5, 6.5, 13.5, 14.)
                || line(8., 9., 8., 11.5)
                || y < 6.5
                    && (if y < 4.5 {
                        arc(8., 4.5, 3.)
                    } else {
                        ((x - 8.).abs() - 3.).abs() < 0.59
                    })
        }
        Action::Help => {
            arc(8., 8., 6.5)
                || y < 6.5 && arc(8., 6.5, 2.)
                || line(10., 6.5, 8., 8.5)
                || line(8., 8.5, 8., 9.5)
                || line(8., 11.4, 8., 11.8)
        }
        Action::Updates => {
            arc(8., 8., 6.5)
                || line(8., 4.5, 8., 11.5)
                || line(5., 7.5, 8., 4.5)
                || line(8., 4.5, 11., 7.5)
        }
        Action::Quit => {
            (y >= 8. || (x - 8.).abs() >= 3.) && arc(8., 8.5, 6.) || line(8., 1.5, 8., 8.)
        }
        Action::Unavailable => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_has_aligned_icons_groups_and_a_session_scoped_lock() {
        for (dpi, signed_in) in [(96, false), (144, true), (192, false)] {
            let menu = build(dpi, signed_in).unwrap();
            assert_eq!(menu.icons.len(), 5);
            unsafe {
                assert_eq!(GetMenuItemCount(Some(menu.handle)), 7);
                assert_eq!(GetMenuItemID(menu.handle, 0), 1);
                assert_eq!(GetMenuItemID(menu.handle, 6), 5);
                assert_eq!(
                    GetMenuState(menu.handle, 2, MF_BYCOMMAND) & MF_GRAYED.0 == 0,
                    signed_in
                );
            }
        }
    }
}
