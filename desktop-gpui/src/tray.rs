//! Windows notification area. The shell owns the context menu's modal loop;
//! keep that loop off GPUI and send only explicit, typed actions back.
mod menu;

use std::{
    cell::{Cell, OnceCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Show,
    Lock,
    Help,
    Updates,
    Quit,
    Unavailable,
}

pub(super) struct Tray {
    window: usize,
    signed_in: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

const CLASS: PCWSTR = w!("LumaPier.NotificationArea");
const CALLBACK: u32 = WM_APP + 1;
const STOP: u32 = WM_APP + 2;
const ID: u32 = 1;
const RETRY: usize = 1;
const KEY_SELECT: u32 = WM_USER + 1; // NIN_KEYSELECT
const FAILED: &str = "系统托盘不可用，关闭主界面将退出应用";

impl Tray {
    pub(super) fn start() -> Result<(Self, async_channel::Receiver<Action>), String> {
        let (actions, events) = async_channel::unbounded();
        let (ready, startup) = mpsc::sync_channel(1);
        let signed_in = Arc::new(AtomicBool::new(false));
        let status = signed_in.clone();
        let worker = thread::Builder::new()
            .name("lumapier-tray".into())
            .spawn(move || {
                if let Ok(state) = State::create(actions, status) {
                    STATE.with(|slot| slot.get_or_init(|| state).run(ready));
                }
            })
            .map_err(|_| FAILED)?;
        let window = startup
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| FAILED)?;
        Ok((
            Self {
                window,
                signed_in,
                worker: Some(worker),
            },
            events,
        ))
    }

    pub(super) fn set_signed_in(&self, signed_in: bool) {
        self.signed_in.store(signed_in, Ordering::Release);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: PostMessage takes no borrowed data, destruction is on the owner thread.
        if let Some(worker) = self.worker.take()
            && !worker.is_finished()
            && unsafe { PostMessageW(Some(HWND(self.window as _)), STOP, WPARAM(0), LPARAM(0)) }
                .is_ok()
        {
            let _ = worker.join();
        }
    }
}

// One hidden top-level window receives TaskbarCreated after Explorer restarts.
// Thread-local state is never transferred or mutably borrowed across callbacks.
thread_local! {
    static STATE: OnceCell<State> = const { OnceCell::new() };
}

struct State {
    instance: HINSTANCE,
    icon: NOTIFYICONDATAW,
    taskbar_created: u32,
    attempts: Cell<u8>,
    menu_open: Cell<bool>,
    stopping: Cell<bool>,
    signed_in: Arc<AtomicBool>,
    actions: async_channel::Sender<Action>,
}

impl State {
    fn create(
        actions: async_channel::Sender<Action>,
        signed_in: Arc<AtomicBool>,
    ) -> Result<Self, ()> {
        // SAFETY: static class name and resource 1 (windows.rc); LR_SHARED leaves
        // icon ownership with Windows. The callback runs only on this thread.
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).map_err(|_| ())?.into();
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            let icon = LoadImageW(
                Some(instance),
                PCWSTR(1 as _),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            )
            .map_err(|_| ())?;
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: Some(callback),
                ..Default::default()
            };
            if taskbar_created == 0 || RegisterClassW(&class) == 0 {
                return Err(());
            }
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("LumaPier"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            ) else {
                let _ = UnregisterClassW(CLASS, Some(instance));
                return Err(());
            };
            let mut tip = [0; 128];
            for (dst, ch) in tip.iter_mut().zip("LumaPier".encode_utf16()) {
                *dst = ch
            }
            Ok(Self {
                instance,
                taskbar_created,
                icon: NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: ID,
                    uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                    uCallbackMessage: CALLBACK,
                    hIcon: HICON(icon.0),
                    szTip: tip,
                    Anonymous: NOTIFYICONDATAW_0 {
                        uVersion: NOTIFYICON_VERSION_4,
                    },
                    ..Default::default()
                },
                attempts: Cell::new(0),
                menu_open: Cell::new(false),
                stopping: Cell::new(false),
                signed_in,
                actions,
            })
        }
    }

    fn install(&self) -> bool {
        // SAFETY: icon, window and callback all belong to this thread.
        unsafe {
            (Shell_NotifyIconW(NIM_ADD, &self.icon).as_bool()
                || Shell_NotifyIconW(NIM_MODIFY, &self.icon).as_bool())
                && Shell_NotifyIconW(NIM_SETVERSION, &self.icon).as_bool()
        }
    }

    fn run(&self, ready: mpsc::SyncSender<usize>) {
        let hwnd = self.icon.hWnd;
        // SAFETY: this thread owns the window through the entire message loop.
        unsafe {
            if self.install() && ready.send(hwnd.0 as usize).is_ok() {
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if !self.stopping.get() {
                    let _ = self.actions.try_send(Action::Unavailable);
                }
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.icon);
            let _ = DestroyWindow(hwnd);
            let _ = UnregisterClassW(CLASS, Some(self.instance));
        }
    }

    fn stop(&self) {
        // EndMenu unwinds TrackPopupMenu before the outer loop releases handles.
        unsafe {
            if self.menu_open.get() {
                let _ = EndMenu();
            }
            PostQuitMessage(0);
        }
    }

    fn restore(&self) {
        let hwnd = self.icon.hWnd;
        unsafe {
            if self.attempts.get() != 0 {
                let _ = KillTimer(Some(hwnd), RETRY);
            }
            if self.install() {
                self.attempts.set(0);
            } else if self.attempts.get() >= 5 || SetTimer(Some(hwnd), RETRY, 1000, None) == 0 {
                self.stop();
            } else {
                self.attempts.set(self.attempts.get() + 1);
            }
        }
    }

    fn notify(&self, event: u32, position: usize) {
        let action = match event {
            NIN_SELECT | KEY_SELECT => Action::Show,
            WM_CONTEXTMENU if !self.menu_open.replace(true) => {
                let point = POINT {
                    x: position as i16 as i32,
                    y: (position >> 16) as i16 as i32,
                };
                let signed_in = self.signed_in.load(Ordering::Acquire);
                let selected = menu::open(self.icon.hWnd, point, signed_in);
                self.menu_open.set(false);
                if self.stopping.get() {
                    return;
                }
                match selected {
                    Ok(Some(action)) => action,
                    Ok(None) => {
                        unsafe {
                            let _ = Shell_NotifyIconW(NIM_SETFOCUS, &self.icon);
                        }
                        return;
                    }
                    Err(_) => Action::Show,
                }
            }
            _ => return,
        };
        if self.actions.try_send(action).is_err() {
            self.stop();
        }
    }
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    STATE.with(|slot| {
        if let Some(state) = slot.get() {
            match msg {
                CALLBACK if (l.0 as u32 >> 16) == ID => state.notify(l.0 as u16 as u32, w.0),
                STOP => {
                    state.stopping.set(true);
                    state.stop();
                }
                WM_CLOSE => state.stop(),
                WM_TIMER if w.0 == RETRY => state.restore(),
                x if x == state.taskbar_created => state.restore(),
                _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
            }
            LRESULT(0)
        } else {
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Explorer and the embedded Windows application icon"]
    fn explorer_notifications_restore_and_drop_removes_the_window() {
        let (tray, events) = Tray::start().unwrap();
        let hwnd = HWND(tray.window as _);
        let post = |message, argument| unsafe {
            PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(argument)).unwrap();
        };
        let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        assert_ne!(created, 0);
        // Exercise our window only. Do not restart Explorer or broadcast.
        post(created, 0);
        post(CALLBACK, ((ID + 1) << 16 | NIN_SELECT) as isize);
        for event in [NIN_SELECT, KEY_SELECT] {
            post(CALLBACK, (ID << 16 | event) as isize);
        }
        drop(tray);
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
        assert_eq!(events.try_recv(), Ok(Action::Show));
        assert_eq!(events.try_recv(), Ok(Action::Show));
        assert!(events.is_closed() && events.is_empty());
    }
}
