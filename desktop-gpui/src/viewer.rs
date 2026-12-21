//! WebView2 runs on its own STA. Only validated, public connection URLs cross
//! the thread boundary. Neither the GPUI account nor a native bridge is exposed.
use std::{
    collections::HashMap,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{EventLoopBuilderExtWindows, IconExtWindows},
    },
    window::{Icon, Window, WindowBuilder},
};
use url::Url;
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const UNAVAILABLE: &str = "会话窗口无法启动，请检查 WebView2 或改用浏览器打开";
const CANCELLED: &str = "登录状态已改变，已取消打开会话";
type Answer = Result<(), String>;
static LOOP: OnceLock<Option<EventLoopProxy<Command>>> = OnceLock::new();

#[derive(Default)]
pub(super) struct Group(Arc<AtomicBool>);
#[derive(Clone)]
pub(super) struct Ticket(Arc<AtomicBool>);

impl Group {
    pub fn ticket(&self) -> Ticket {
        Ticket(self.0.clone())
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        if let Some(Some(proxy)) = LOOP.get() {
            let _ = proxy.send_event(Command::Close(self.0.clone()));
        }
    }
}

enum Command {
    Open(Ticket, Url, mpsc::SyncSender<Answer>),
    Close(Arc<AtomicBool>),
    WatchEntry(tao::window::WindowId),
    #[cfg(test)]
    Profiles(mpsc::SyncSender<Vec<std::path::PathBuf>>),
}

impl Ticket {
    fn closed(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    // Called on the background executor, never the GPUI thread.
    pub fn open(self, url: Url) -> Answer {
        if self.closed() {
            return Err(CANCELLED.into());
        }
        let proxy = LOOP.get_or_init(start).as_ref().ok_or(UNAVAILABLE)?;
        let (tx, rx) = mpsc::sync_channel(1);
        proxy
            .send_event(Command::Open(self, url, tx))
            .map_err(|_| UNAVAILABLE)?;
        rx.recv_timeout(Duration::from_secs(25))
            .map_err(|_| UNAVAILABLE)?
    }
}

// WebView2 still holds files briefly after Close. Retry only for the unique
// temporary directory we created, without sleeping in either UI event loop.
struct Profile(Option<tempfile::TempDir>);
impl Drop for Profile {
    fn drop(&mut self) {
        let Some(dir) = self.0.take() else { return };
        let _ = std::thread::Builder::new()
            .name("lumapier-viewer-cleanup".into())
            .spawn(move || {
                for delay in [150, 300, 600, 1200, 2400] {
                    std::thread::sleep(Duration::from_millis(delay));
                    if std::fs::remove_dir_all(dir.path()).is_ok() {
                        let _ = dir.keep();
                        return;
                    }
                }
            });
    }
}

struct Viewer {
    owner: Ticket,
    view: WebView,
    entry: Url,
    window: Window,
    _context: WebContext,
    _profile: Profile,
}

fn allows(entry: &Url, raw: &str) -> bool {
    let Ok(next) = Url::parse(raw) else {
        return false;
    };
    if next.origin() != entry.origin()
        || !next.username().is_empty()
        || next.password().is_some()
        || next.query().is_some()
    {
        return false;
    }
    let watch = entry
        .fragment()
        .is_some_and(|hash| hash.ends_with("&mode=watch"));
    match next.path() {
        "/webclient/" => {
            next.fragment() == entry.fragment() || (!watch && next.fragment().is_none())
        }
        "/webclient/viewer.html" => {
            next.fragment() == Some("watch") || (!watch && next.fragment().is_none())
        }
        _ => false,
    }
}

impl Viewer {
    fn new(
        target: &EventLoopWindowTarget<Command>,
        owner: Ticket,
        url: Url,
    ) -> Result<Self, String> {
        if owner.closed() {
            return Err(CANCELLED.into());
        }
        let mode = if url
            .fragment()
            .is_some_and(|hash| hash.ends_with("&mode=watch"))
        {
            "观看模式"
        } else {
            "远程桌面"
        };
        let window = WindowBuilder::new()
            .with_title(format!(
                "LumaPier · {mode} · {}",
                url.origin().ascii_serialization()
            ))
            .with_window_icon(Icon::from_resource(1, None).ok())
            .with_inner_size(LogicalSize::new(1100., 720.))
            .with_min_inner_size(LogicalSize::new(560., 440.))
            .with_visible(false)
            .build(target)
            .map_err(|_| UNAVAILABLE)?;
        let profile = tempfile::Builder::new()
            .prefix("LumaPier-Viewer-")
            .tempdir()
            .map_err(|_| UNAVAILABLE)?;
        let mut context = WebContext::new(Some(profile.path().to_owned()));
        let profile = Profile(Some(profile));
        let entry = url.clone();
        let window_id = window.id();
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_incognito(true)
            .with_devtools(false)
            .with_general_autofill_enabled(false)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_browser_extensions_enabled(false)
            .with_download_started_handler(|_, _| false)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_url(url.as_str())
            .with_navigation_handler(move |raw| {
                if allows(&url, &raw) {
                    return true;
                }
                // The viewer's Back link points to the generic control page.
                // Reopen the original watch-only entry outside the COM callback.
                if raw == url[..url::Position::AfterPath]
                    && let Some(Some(queue)) = LOOP.get()
                {
                    let _ = queue.send_event(Command::WatchEntry(window_id));
                }
                false
            })
            .build(&window)
            .map_err(|_| UNAVAILABLE)?;
        if owner.closed() {
            return Err(CANCELLED.into());
        }
        Ok(Self {
            owner,
            view,
            entry,
            window,
            _context: context,
            _profile: profile,
        })
    }
}

fn start() -> Option<EventLoopProxy<Command>> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("lumapier-viewer".into())
        .spawn(move || {
            let mut queue = EventLoopBuilder::<Command>::with_user_event()
                .with_any_thread(true)
                .build();
            if tx.send(queue.create_proxy()).is_err() {
                return;
            }
            let mut windows = HashMap::new();
            queue.run_return(move |event, target, flow| {
                *flow = ControlFlow::Wait;
                match event {
                    Event::UserEvent(Command::Open(owner, url, reply)) => {
                        match Viewer::new(target, owner, url) {
                            Ok(viewer) => {
                                if reply.send(Ok(())).is_ok() {
                                    #[cfg(not(test))]
                                    viewer.window.set_visible(true);
                                    windows.insert(viewer.window.id(), viewer);
                                }
                            }
                            Err(e) => {
                                let _ = reply.send(Err(e));
                            }
                        }
                    }
                    Event::UserEvent(Command::WatchEntry(id)) => {
                        if let Some(viewer) = windows.get(&id)
                            && !viewer.owner.closed()
                        {
                            let _ = viewer.view.load_url(viewer.entry.as_str());
                        }
                    }
                    Event::UserEvent(Command::Close(group)) => {
                        windows.retain(|_, v| !Arc::ptr_eq(&v.owner.0, &group))
                    }
                    Event::WindowEvent {
                        window_id,
                        event: WindowEvent::CloseRequested,
                        ..
                    } => {
                        windows.remove(&window_id);
                    }
                    #[cfg(test)]
                    Event::UserEvent(Command::Profiles(reply)) => {
                        let _ = reply.send(
                            windows
                                .values()
                                .map(|v| v._profile.0.as_ref().unwrap().path().to_owned())
                                .collect(),
                        );
                    }
                    _ => {}
                }
            });
        })
        .ok()?;
    rx.recv_timeout(Duration::from_secs(5)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watch_cannot_navigate_to_control_and_navigation_stays_on_viewer() {
        let watch = Url::parse("https://example.org/webclient/#/?id=Demo&mode=watch").unwrap();
        assert!(allows(&watch, watch.as_str()));
        assert!(allows(
            &watch,
            "https://example.org/webclient/viewer.html#watch"
        ));
        for bad in [
            "https://example.org/webclient/",
            "https://example.org/webclient/#/Demo",
            "https://example.org/webclient/viewer.html",
            "https://example.org/webclient/viewer.html?x#watch",
            "https://other.example.org/webclient/viewer.html#watch",
            "https://name@example.org/webclient/viewer.html#watch",
            "http://example.org/webclient/viewer.html#watch",
            "https://example.org:8080/webclient/viewer.html#watch",
            "https://example.org/",
            "file:///test",
            "javascript:void(0)",
        ] {
            assert!(!allows(&watch, bad), "{bad}");
        }
        let entry = Url::parse("https://example.org/webclient/#/Demo").unwrap();
        assert!(allows(&entry, "https://example.org/webclient/viewer.html"));
        assert!(!allows(&entry, "https://example.org/webclient/#/Other"));
    }
    #[test]
    fn invalidated_ticket_never_opens() {
        let ticket = Group::default().ticket();
        assert_eq!(
            ticket.open(Url::parse("https://example.org/webclient/").unwrap()),
            Err(CANCELLED.into())
        );
    }

    #[test]
    #[ignore = "requires a Windows desktop and WebView2"]
    fn hidden_view_loads_loopback_and_closes_on_logout() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!(
            "http://{}/webclient/#/?id=Demo&mode=watch",
            server.local_addr().unwrap()
        ))
        .unwrap();
        let (sent, received) = mpsc::channel();
        std::thread::spawn(move || {
            let mut step = 0;
            for client in server.incoming() {
                let mut stream = client.unwrap();
                let mut buf = [0; 2048];
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    continue;
                }
                let path = std::str::from_utf8(&buf[..n])
                    .unwrap()
                    .split_whitespace()
                    .nth(1)
                    .unwrap();
                let body = match (step, path) {
                    (_, "/favicon.ico") => "",
                    (0, "/webclient/") => {
                        step = 1;
                        r#"<script>if (location.hash==='#/?id=Demo&mode=watch') location.replace('/webclient/viewer.html#watch')</script>"#
                    }
                    (1, "/webclient/viewer.html") => {
                        step = 2;
                        r#"<script>if (location.hash==='#watch') location.replace('/webclient/')</script>"#
                    }
                    // A cancelled navigation may already have started an HTTP
                    // request. Verify the fragment of the document that runs.
                    (2 | 3, "/webclient/") => {
                        step = 3;
                        r#"<script>fetch(location.hash==='#/?id=Demo&mode=watch' ? '/returned' : '/lost-watch')</script>"#
                    }
                    (3, "/returned") => {
                        sent.send(()).unwrap();
                        break;
                    }
                    _ => panic!("unexpected navigation {step}: {path}"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
            }
        });
        let profiles = || {
            let (tx, rx) = mpsc::sync_channel(1);
            LOOP.get()
                .unwrap()
                .as_ref()
                .unwrap()
                .send_event(Command::Profiles(tx))
                .ok()
                .unwrap();
            rx.recv_timeout(Duration::from_secs(8)).unwrap()
        };
        let group = Group::default();
        group.ticket().open(url).unwrap();
        received.recv_timeout(Duration::from_secs(8)).unwrap();
        let active = profiles();
        assert_eq!(active.len(), 1);
        assert!(active[0].exists());
        drop(group);
        assert!(profiles().is_empty());
        for _ in 0..60 {
            if !active[0].exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("WebView2 profile was not cleaned up");
    }
}
