//! Keep the GPUI window alive only while its notification icon can restore it.
use super::{tray::Action, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{IsIconic, SW_HIDE, SW_RESTORE, SW_SHOW, ShowWindowAsync},
};

fn native(window: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as _))
}

pub(super) fn show(window: &Window, cx: &App) {
    if let Some(hwnd) = native(window) {
        // SAFETY: the handle belongs to this live GPUI window. Defer native
        // visibility changes so window events cannot re-enter GPUI's update.
        unsafe {
            let mode = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindowAsync(hwnd, mode);
        }
    }
    cx.activate(true);
    window.activate_window();
}

pub(super) fn attach(handle: AnyWindowHandle, desktop: &Entity<Desktop>, cx: &mut App) {
    let (icon, events) = match tray::Tray::start() {
        Ok(pair) => pair,
        Err(error) => {
            desktop.update(cx, |v, cx| {
                v.notice = error;
                cx.notify()
            });
            return;
        }
    };
    let weak = desktop.downgrade();
    let close = weak.clone();
    if handle
        .update(cx, move |_, window, cx| {
            window.on_window_should_close(cx, move |w, cx| {
                // The session occupies the workspace. Closing it returns to
                // the device list without terminating the resident app.
                if let Some(v) = close.upgrade()
                    && v.read(cx).live.viewing()
                {
                    v.update(cx, |v, cx| v.stop_live(cx));
                    if w.is_fullscreen() {
                        w.toggle_fullscreen();
                    }
                    return false;
                }
                let hide = close.upgrade().is_some_and(|v| {
                    let view = v.read(cx);
                    view.tray.is_some() && view.settings.close_to_tray && !view.live.engaged()
                });
                if hide && let Some(hwnd) = native(w) {
                    // SAFETY: this callback runs on the window owner while HWND is valid.
                    return !unsafe { ShowWindowAsync(hwnd, SW_HIDE) }.as_bool();
                }
                true
            });
        })
        .is_err()
    {
        return;
    }
    desktop.update(cx, |view, _| view.tray = Some(icon));
    cx.spawn(async move |cx| {
        loop {
            let action = events.recv().await.unwrap_or(Action::Unavailable);
            if handle
                .update(cx, |_, window, cx| {
                    let Some(desktop) = weak.upgrade() else {
                        return;
                    };
                    match action {
                        Action::Help => cx.open_url(chrome::HELP_URL),
                        Action::Updates => cx.open_url(chrome::RELEASES_URL),
                        Action::Show => show(window, cx),
                        Action::Lock => {
                            desktop.update(cx, |view, cx| view.lock(cx));
                            show(window, cx);
                        }
                        Action::Quit => {
                            desktop.update(cx, |view, cx| {
                                view.tray = None;
                                view.clear_session(cx);
                            });
                            window.remove_window();
                        }
                        Action::Unavailable => {
                            desktop.update(cx, |view, cx| {
                                view.tray = None;
                                view.notice = "系统托盘不可用，关闭窗口将直接退出".into();
                                cx.notify();
                            });
                            show(window, cx);
                        }
                    }
                })
                .is_err()
                || matches!(action, Action::Quit | Action::Unavailable)
            {
                break;
            }
        }
    })
    .detach();
}
