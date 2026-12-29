//! LumaPier desktop client. Remote sessions live only inside the signed-in app.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod account;
mod catalog;
mod catalog_consent;
mod chrome;
mod detail;
mod directory;
mod displays;
mod known_apps;
mod launch;
mod live;
mod local_peer;
mod mac_guide;
mod media;
mod permissions;
mod power;
mod rail;
mod recent;
#[cfg(windows)]
mod resident;
mod second_display;
mod settings;
#[cfg(test)]
mod tests;
mod transfer;
#[cfg(windows)]
mod tray;
mod ui;
mod workspace;

use std::{collections::HashSet, sync::Arc, time::Duration};

use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

use account::{Challenge, Device, LoginStep, Session};
use launch::Target;

fn main() {
    let app = application().with_assets(gpui_kit_assets::Assets);
    // LaunchServices also delivers URLs after application startup on macOS.
    let (send, receive) = async_channel::bounded(1);
    app.on_open_urls(move |urls| {
        if let [one] = urls.as_slice()
            && let Some(link) = launch::Handoff::parse(one)
        {
            let _ = send.try_send(link);
        }
    });
    app.run(move |cx| {
        init(cx);
        ui::apply_theme(cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("LumaPier".into()),
                ..component::TitleBar::title_bar_options()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(920.), px(680.)),
                cx,
            ))),
            window_min_size: Some(size(px(740.), px(560.))),
            ..component::TitleBar::window_options()
        };
        match open_window(options, cx, |window, cx| {
            cx.new(|cx| Desktop::new(window, cx))
        }) {
            Ok((handle, desktop)) => {
                #[cfg(windows)]
                resident::attach(handle, &desktop, cx);
                let weak = desktop.downgrade();
                cx.spawn(async move |cx| {
                    while let Ok(link) = receive.recv().await {
                        if weak
                            .update(cx, |v, cx| {
                                if v.session.is_none() {
                                    v.incoming = Some(link);
                                    v.notice = "请登录后核对设备".into();
                                } else if v.busy() || v.live.engaged() {
                                    v.notice = "当前操作尚未完成，请稍后重新选择设备".into();
                                } else {
                                    v.incoming = Some(link);
                                    v.refresh(cx);
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                cx.on_window_closed(move |cx, id| {
                    if id == handle.window_id() {
                        cx.quit();
                    }
                })
                .detach();
                cx.activate(true);
            }
            Err(error) => {
                eprintln!("LumaPier 窗口创建失败：{error}");
                cx.quit();
            }
        }
    });
    #[cfg(windows)]
    second_display::shutdown();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Login,
    Directory,
    Favorites,
    Recent,
    Device,
    Settings,
    Assist,
    Local,
    Sessions,
    Displays,
}

// Requests are serialized. A late poll result cannot restore a signed-out account.
#[derive(Default)]
struct Requests {
    generation: u64,
    label: Option<&'static str>,
}

impl Requests {
    fn start(&mut self, label: &'static str) -> Option<u64> {
        if self.label.is_some() {
            return None;
        }
        self.label = Some(label);
        self.generation = self.generation.wrapping_add(1);
        Some(self.generation)
    }
    fn finish(&mut self, generation: u64) -> bool {
        self.generation == generation && self.label.take().is_some()
    }
    fn invalidate(&mut self) {
        self.label = None;
        self.generation = self.generation.wrapping_add(1);
    }
}

fn default_site() -> String {
    option_env!("LUMAPIER_PUBLIC_PROFILE")
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|data| account::normalize_site(data["api"].as_str()?).ok())
        .unwrap_or_default()
}

#[derive(Default)]
struct Directory {
    devices: Vec<Device>,
    selected: Option<String>,
    // Old servers don't sync stars. Never persist these across logout or transfer.
    local_stars: HashSet<String>,
}

impl Directory {
    fn selected(&self) -> Option<&Device> {
        self.devices
            .iter()
            .find(|d| Some(&d.id) == self.selected.as_ref())
    }
    fn star(&self, d: &Device) -> bool {
        d.favorite
            .unwrap_or_else(|| self.local_stars.contains(&d.id))
    }
    fn replace(&mut self, mut devices: Vec<Device>) {
        devices.sort_by_key(|d| match d.online {
            Some(true) => 0,
            None => 1,
            Some(false) => 2,
        });
        let ids: HashSet<_> = devices.iter().map(|d| d.id.as_str()).collect();
        self.local_stars.retain(|id| ids.contains(id.as_str()));
        self.devices = devices;
        if self.selected().is_none() {
            self.selected = None;
        }
    }

    fn matching(&self, query: &str, favorites: bool) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        let grouped = directory::id_fragment(&q);
        self.devices
            .iter()
            .enumerate()
            .filter(|(_, d)| {
                (!favorites || self.star(d))
                    && (q.is_empty()
                        || grouped.as_ref().is_some_and(|id| d.id.contains(id))
                        || [&d.name, &d.alias, &d.platform, &d.id]
                            .iter()
                            .any(|v| v.to_lowercase().contains(&q)))
            })
            .map(|(idx, _)| idx)
            .collect()
    }
}

struct Desktop {
    page: Page,
    settings: settings::Settings,
    details: detail::DetailState,
    local_name: String,
    local_peer: Option<Device>,
    live: live::Live,
    transfer: transfer::Transfer,
    power: power::Power,
    catalog: catalog::Catalog,
    window: AnyWindowHandle,
    devices_expanded: bool,
    assist_expanded: bool,
    assist_guide: bool,
    assist_choice: Option<(String, i32)>,
    focus: FocusHandle,
    active: bool,
    incoming: Option<launch::Handoff>,
    sessions: Vec<account::LoginDevice>,
    revoking: Option<i32>,
    session_note: String,
    refreshing: bool,
    online_only: bool,
    session: Option<Session>,
    directory: Directory,
    // An empty directory is conclusive only after this account has synced.
    directory_pending: bool,
    directory_error: Option<String>,
    recent: recent::Recents,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    listing: directory::DirectoryView,
    chrome: chrome::Chrome,
    _display_events: Subscription,
    requests: Requests,
    notice: String,
    challenge: Option<Challenge>,
    providers: Vec<String>,
    site: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    code: Entity<InputState>,
    search: Entity<InputState>,
    remote: Entity<InputState>,
    logo: Arc<Image>,
    landscape: Arc<Image>,
    waiting_browser: bool,
    mac_access: Option<permissions::Status>,
    restore_retry: bool,
    vault_epoch: Arc<std::sync::atomic::AtomicU64>,
}

struct ResetInputs;
impl EventEmitter<ResetInputs> for Desktop {}

impl Desktop {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Self::load_settings(window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |this, window, cx| {
            this.active = window.is_window_active();
            if !this.active {
                this.release_live_input();
            } else if !cfg!(test) && this.mac_access.is_some() {
                this.mac_access = permissions::status();
                cx.notify();
            }
        })
        .detach();
        #[cfg(not(test))]
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(10))
                    .await;
                if this
                    .update(cx, |v, cx| {
                        if v.live.ready
                            && !v.live.engaged()
                            && v.settings.auto_refresh
                            && v.session.is_some()
                            && !v.busy()
                        {
                            v.background_refresh(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let incoming = launch::incoming();
        let site = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://…")
                .default_value(settings.site_or_default())
        });
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("用户名"));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("密码").masked(true));
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("验证码"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索名称、编号或系统"));
        let remote = cx.new(|cx| InputState::new(window, cx).placeholder("输入 10 位设备 ID"));
        cx.subscribe(&search, |v, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                v.listing.reset_scroll();
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(
            &cx.entity(),
            window,
            |this, _, _: &ResetInputs, window, cx| {
                for input in [
                    &this.password,
                    &this.code,
                    &this.remote,
                    &this.search,
                    &this.username,
                ] {
                    input.update(cx, |state, cx| state.set_value("", window, cx));
                }
            },
        )
        .detach();
        Self::observe_assist_id(&remote, window, cx);
        cx.subscribe_in(&username, window, |v, _, event: &InputEvent, window, cx| {
            if v.page == Page::Login && !v.busy() && matches!(event, InputEvent::PressEnter { .. })
            {
                v.password.update(cx, |s, cx| s.focus(window, cx));
            }
        })
        .detach();
        for input in [&password, &code] {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.page == Page::Login {
                    this.submit(window, cx);
                }
            })
            .detach();
        }
        let mut desktop = Self {
            page: Page::Login,
            settings,
            details: detail::DetailState::new(window, cx),
            focus,
            active: window.is_window_active(),
            local_name: account::local_name(),
            local_peer: None,
            live: Default::default(),
            transfer: Default::default(),
            power: Default::default(),
            catalog: Default::default(),
            window: window.window_handle(),
            devices_expanded: true,
            assist_expanded: true,
            assist_guide: false,
            assist_choice: None,
            incoming,
            sessions: Vec::new(),
            revoking: None,
            session_note: String::new(),
            refreshing: false,
            online_only: false,
            session: None,
            directory: Directory::default(),
            directory_pending: true,
            directory_error: None,
            recent: Default::default(),
            #[cfg(windows)]
            tray: None,
            listing: directory::DirectoryView::default(),
            chrome: chrome::Chrome::default(),
            _display_events: Self::observe_display_changes(cx),
            requests: Requests::default(),
            notice: String::new(),
            challenge: None,
            providers: Vec::new(),
            site,
            username,
            password,
            code,
            search,
            remote,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../assets/lumapier.svg").to_vec(),
            )),
            landscape: Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../assets/lumapier-landscape.webp").to_vec(),
            )),
            waiting_browser: false,
            mac_access: if cfg!(test) {
                None
            } else {
                permissions::status()
            },
            restore_retry: false,
            vault_epoch: Default::default(),
        };
        if !cfg!(test) && desktop.settings.remember_login {
            desktop.resume_login(cx);
        }
        desktop
    }

    fn resume_login(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.session.is_some() || !self.settings.remember_login {
            return;
        }
        let site = self.settings.site_or_default();
        self.restore_retry = false;
        self.action(
            "正在验证本机登录",
            cx,
            move || Ok(account::restore(&site)),
            |v, result, cx| match result {
                Ok(Some(session)) if v.settings.remember_login => v.signed_in(session, cx),
                Ok(_) => {}
                Err(error) => {
                    v.restore_retry = error != account::EXPIRED;
                    v.notice = error;
                }
            },
        );
    }

    fn clear_saved_site(&mut self, cx: &mut Context<Self>) {
        self.set_remember_login(false, cx);
    }

    fn set_remember_login(&mut self, enabled: bool, cx: &mut Context<Self>) {
        use std::sync::atomic::Ordering;
        self.restore_retry = false;
        let epoch = self.vault_epoch.clone();
        let ticket = epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let site = self.site.read(cx).value().to_string();
        let session = self.session.clone();
        if !account::CAN_REMEMBER {
            return;
        }
        // Serialize vault writes across rapid checkbox changes. A late task
        // must not save an older account after the user signed out or switched.
        let job = cx.background_executor().spawn(async move {
            static WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _guard = WRITES
                .lock()
                .map_err(|_| String::from("本机登录信息保存失败"))?;
            if ticket != epoch.load(Ordering::SeqCst) {
                return Ok(());
            }
            if enabled {
                if let Some(s) = session {
                    s.remember()?;
                }
            } else {
                account::forget_site(&site)?;
            }
            Ok::<_, String>(())
        });
        cx.spawn(async move |this, cx| {
            if let Err(e) = job.await {
                let _ = this.update(cx, |v, cx| {
                    if ticket == v.vault_epoch.load(Ordering::SeqCst) {
                        v.notice = e;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn forget_login(&mut self) {
        self.vault_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(s) = &self.session
            && s.forget().is_err()
        {
            eprintln!("无法清理本机登录，正在结束会话");
        }
    }

    fn busy(&self) -> bool {
        self.requests.label.is_some()
    }

    fn action<R: Send + 'static>(
        &mut self,
        label: &'static str,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<R, String> + Send + 'static,
        done: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static,
    ) {
        let Some(generation) = self.requests.start(label) else {
            return;
        };
        self.notice.clear();
        cx.notify();
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            // The entity may already have been closed.
            let _ = this.update(cx, move |view, cx| {
                if !view.requests.finish(generation) {
                    return;
                }
                match result {
                    Ok(value) => done(view, value, cx),
                    Err(reason) => {
                        if reason == account::EXPIRED {
                            view.forget_login();
                            view.clear_session(cx);
                        }
                        view.waiting_browser = false;
                        view.notice = reason;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.waiting_browser || self.page != Page::Login {
            return;
        }
        if !self.site_ready(cx) {
            return;
        }
        if let Some(challenge) = self.challenge.clone() {
            let code = self.code.read(cx).value().trim().to_owned();
            if code.is_empty() {
                self.notice = "请输入验证码".into();
                cx.notify();
                return;
            }
            self.code
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.action(
                "正在验证",
                cx,
                move || challenge.verify(&code),
                Self::accept,
            );
        } else {
            let site = self.site.read(cx).value().trim().to_owned();
            let username = self.username.read(cx).value().trim().to_owned();
            let password = self.password.read(cx).value();
            if username.is_empty() || password.is_empty() {
                self.notice = "请填写用户名和密码".into();
                cx.notify();
                return;
            }
            self.password
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.action(
                "正在登录",
                cx,
                move || account::login(&site, &username, &password),
                Self::accept,
            );
        }
    }

    fn site_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if account::normalize_site(&self.site.read(cx).value()).is_ok() {
            return true;
        }
        self.open_network(cx);
        self.notice = "请先在网络设置中保存登录站点".into();
        cx.notify();
        false
    }

    fn providers(&mut self, cx: &mut Context<Self>) {
        if !self.site_ready(cx) {
            return;
        }
        let site = self.site.read(cx).value().trim().to_owned();
        self.action(
            "正在查询登录方式",
            cx,
            move || account::providers(&site),
            |view, providers, cx| {
                if providers.is_empty() {
                    view.notice = "此站点未启用浏览器授权".into()
                } else if providers.len() == 1 {
                    view.sso(providers[0].clone(), cx)
                } else {
                    view.providers = providers;
                }
            },
        );
    }

    fn sso(&mut self, provider: String, cx: &mut Context<Self>) {
        let site = self.site.read(cx).value().trim().to_owned();
        self.action(
            "正在准备授权",
            cx,
            move || account::begin_sso(&site, &provider),
            |view, login, cx| {
                cx.open_url(&login.url);
                let Some(generation) = view.requests.start("请在浏览器中完成登录") else {
                    return;
                };
                view.waiting_browser = true;
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        if !matches!(
                            this.update(cx, |v, _| v.requests.generation == generation),
                            Ok(true)
                        ) {
                            break;
                        }
                        let poll = login.clone();
                        let response = cx
                            .background_executor()
                            .spawn(async move { poll.poll() })
                            .await;
                        if matches!(response, Ok(None)) {
                            continue;
                        }
                        let _ = this.update(cx, move |v, cx| {
                            if !v.requests.finish(generation) {
                                return;
                            }
                            v.waiting_browser = false;
                            match response {
                                Ok(Some(step)) => v.accept(step, cx),
                                Err(message) => v.notice = message,
                                Ok(None) => {}
                            }
                            cx.notify();
                        });
                        break;
                    }
                })
                .detach();
            },
        );
    }

    fn accept(&mut self, step: LoginStep, cx: &mut Context<Self>) {
        self.challenge = None;
        match step {
            LoginStep::Verify(c) => self.challenge = Some(c),
            LoginStep::SignedIn(session)
                if self.settings.remember_login && account::CAN_REMEMBER =>
            {
                // Exchange only newly authenticated sessions. A restored
                // desktop grant must never mint another grant on startup.
                self.action(
                    "正在保存本机登录",
                    cx,
                    move || session.persistent(),
                    Self::signed_in,
                );
            }
            LoginStep::SignedIn(session) => self.signed_in(session, cx),
        }
    }

    fn signed_in(&mut self, session: Session, cx: &mut Context<Self>) {
        cx.emit(ResetInputs);
        self.providers.clear();
        self.session = Some(session.clone());
        self.restore_retry = false;
        self.live.allow = self.settings.allow_account && cfg!(any(windows, target_os = "macos"));
        self.set_remember_login(self.settings.remember_login, cx);
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            tray.set_signed_in(true);
        }
        self.page = self.settings.home();
        self.start_live(session, cx);
    }

    fn clear_session(&mut self, cx: &mut Context<Self>) {
        self.requests.invalidate();
        self.restore_retry = false;
        self.waiting_browser = false;
        self.session = None;
        self.reset_live(cx);
        self.local_peer = None;
        self.directory = Directory::default();
        self.directory_pending = true;
        self.directory_error = None;
        self.recent = Default::default();
        self.assist_guide = false;
        self.assist_choice = None;
        #[cfg(windows)]
        {
            if let Some(tray) = &self.tray {
                tray.set_signed_in(false);
            }
        }
        self.listing = directory::DirectoryView::default();
        self.chrome = chrome::Chrome::default();
        self.details.reset();
        self.sessions.clear();
        self.revoking = None;
        self.refreshing = false;
        self.online_only = false;
        self.session_note.clear();
        self.incoming = None;
        self.challenge = None;
        self.providers.clear();
        self.page = Page::Login;
        self.notice.clear();
        cx.emit(ResetInputs);
        cx.notify();
    }

    fn lock(&mut self, cx: &mut Context<Self>) {
        self.forget_login();
        let session = self.session.take();
        self.clear_session(cx);
        self.notice = "已安全锁定，请重新登录".into();
        if let Some(session) = session {
            // Clearing the local UI and closing the viewer must not wait on the network.
            cx.background_executor()
                .spawn(async move {
                    if session.logout().is_err() {
                        eprintln!("已锁定本机，未能确认服务端会话已注销");
                    }
                })
                .detach();
        }
    }

    fn logout(&mut self, cx: &mut Context<Self>) {
        self.forget_login();
        let session = self.session.take();
        self.clear_session(cx);
        if let Some(session) = session {
            self.action(
                "正在退出",
                cx,
                move || session.logout(),
                |v, _, _| v.notice = "已退出登录".into(),
            );
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Sessions {
            self.load_sessions(cx);
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        self.action(
            "正在同步设备",
            cx,
            move || Ok(session.directory()),
            |v, result, cx| {
                let devices = match result {
                    Ok(devices) => devices,
                    Err(reason) => {
                        v.sync_failed(reason, cx);
                        return;
                    }
                };
                v.apply_directory(devices, cx);
                if let Some(link) = v.incoming.take()
                    && let Some(session) = v.session.as_ref()
                {
                    if v.local_peer.as_ref().is_some_and(|d| {
                        link.matches(&session.site, &session.guid, &d.id, d.row_id)
                    }) {
                        v.go(Page::Local, cx);
                        v.notice = "已定位到本机，无需远程连接".into();
                    } else if let Some(d) = v
                        .directory
                        .devices
                        .iter()
                        .find(|d| link.matches(&session.site, &session.guid, &d.id, d.row_id))
                    {
                        let id = d.id.clone();
                        v.select_device(id, cx);
                        v.notice = "已核对设备，请确认目标后点击进入桌面".into();
                    } else {
                        v.notice = "请确认登录站点、账号和设备归属与发起请求的控制台一致".into();
                    }
                }
                if v.page == Page::Sessions {
                    v.load_sessions(cx);
                }
            },
        );
    }

    fn apply_directory(&mut self, (local, devices): (Device, Vec<Device>), cx: &mut Context<Self>) {
        self.directory_pending = false;
        self.directory_error = None;
        self.local_peer = Some(local);
        let previous = self.directory.selected().map(|d| (d.id.clone(), d.row_id));
        self.chrome.observe(&self.directory.devices, &devices);
        self.directory.replace(devices);
        self.recent.sync(self.session.as_ref(), &self.directory);
        if previous.is_some()
            && previous != self.directory.selected().map(|d| (d.id.clone(), d.row_id))
        {
            self.directory.selected = None;
            self.details.reset();
            if self.page == Page::Device {
                self.go(Page::Directory, cx);
                self.notice = "设备记录已变化，请重新选择".into();
            }
        }
    }

    fn sync_failed(&mut self, reason: String, cx: &mut Context<Self>) {
        if reason == account::EXPIRED {
            self.forget_login();
            self.clear_session(cx);
            self.notice = reason;
        } else {
            self.directory_pending = true;
            self.directory_error = Some(reason);
            for device in &mut self.directory.devices {
                device.online = None;
            }
        }
    }

    #[cfg(not(test))]
    fn background_refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let generation = self.requests.generation;
        self.refreshing = true;
        let task = cx
            .background_executor()
            .spawn(async move { session.directory() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                v.refreshing = false;
                if generation != v.requests.generation || v.session.is_none() {
                    return;
                }
                match result {
                    Ok(devices) => v.apply_directory(devices, cx),
                    Err(reason) => v.sync_failed(reason, cx),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn favorite(&mut self, cx: &mut Context<Self>) {
        if let Some(device) = self.directory.selected().cloned() {
            self.toggle_favorite(device, cx);
        }
    }

    fn toggle_favorite(&mut self, d: Device, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy() || self.is_local_id(&d.id, cx) {
            return;
        }
        let enable = !self.directory.star(&d);
        if d.favorite.is_none() {
            if enable {
                self.directory.local_stars.insert(d.id);
            } else {
                self.directory.local_stars.remove(&d.id);
            }
            self.notice = "此站点未启用收藏同步，变更仅在本次登录有效".into();
            cx.notify();
            return;
        }
        self.action(
            "正在保存收藏",
            cx,
            move || session.set_favorite(&d, enable),
            |v, _, cx| v.refresh(cx),
        );
    }
}
