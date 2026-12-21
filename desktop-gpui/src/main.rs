//! Independent preview shell. No startup IPC, inbound service or credential store.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod launch;
mod media;
#[cfg(test)]
mod tests;
mod ui;

use std::{collections::HashSet, sync::Arc, time::Duration};

use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

use account::{Challenge, Device, LoginStep, Session};
use launch::Target;

fn main() {
    application()
        .with_assets(gpui_kit_assets::Assets)
        .run(|cx| {
            init(cx);
            ui::apply_theme(cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("LumaPier · GPUI".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(680.)),
                    cx,
                ))),
                window_min_size: Some(size(px(740.), px(560.))),
                ..WindowOptions::default()
            };
            match open_window(options, cx, |window, cx| {
                cx.new(|cx| Desktop::new(window, cx))
            }) {
                Ok((handle, _)) => {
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Login,
    Directory,
    Favorites,
    Device,
    Settings,
    Assist,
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
        self.devices
            .iter()
            .enumerate()
            .filter(|(_, d)| {
                (!favorites || self.star(d))
                    && (q.is_empty()
                        || [&d.name, &d.platform, &d.id]
                            .iter()
                            .any(|v| v.to_lowercase().contains(&q)))
            })
            .map(|(idx, _)| idx)
            .collect()
    }
}

struct Desktop {
    page: Page,
    session: Option<Session>,
    directory: Directory,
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
}

struct ResetInputs;
impl EventEmitter<ResetInputs> for Desktop {}

impl Desktop {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let site = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://…")
                .default_value(default_site())
        });
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("用户名"));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("密码").masked(true));
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("验证码"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索名称、编号或系统"));
        let remote = cx.new(|cx| InputState::new(window, cx).placeholder("对方的设备 ID"));
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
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
        cx.subscribe_in(&site, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.password
                    .update(cx, |state, cx| state.set_value("", window, cx));
                this.challenge = None;
                this.providers.clear();
                this.notice.clear();
                cx.notify();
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
        Self {
            page: Page::Login,
            session: None,
            directory: Directory::default(),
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
                include_bytes!("../../flutter/assets/lumapier-landscape.webp").to_vec(),
            )),
            waiting_browser: false,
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
        if self.busy() {
            return;
        }
        if let Some(challenge) = self.challenge.clone() {
            let code = self.code.read(cx).value().trim().to_owned();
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

    fn providers(&mut self, cx: &mut Context<Self>) {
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
            LoginStep::SignedIn(session) => {
                cx.emit(ResetInputs);
                self.providers.clear();
                self.session = Some(session);
                self.page = Page::Directory;
                self.refresh(cx);
            }
        }
    }

    fn clear_session(&mut self, cx: &mut Context<Self>) {
        self.requests.invalidate();
        self.waiting_browser = false;
        self.session = None;
        self.directory = Directory::default();
        self.challenge = None;
        self.providers.clear();
        self.page = Page::Login;
        self.notice.clear();
        cx.emit(ResetInputs);
        cx.notify();
    }

    fn logout(&mut self, cx: &mut Context<Self>) {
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
        let Some(session) = self.session.clone() else {
            return;
        };
        self.action(
            "正在同步设备",
            cx,
            move || session.directory(),
            |v, devices, _| {
                v.directory.replace(devices);
                if v.page == Page::Device && v.directory.selected().is_none() {
                    v.page = Page::Directory;
                    v.notice = "设备已不在当前账户下".into();
                }
            },
        );
    }

    fn favorite(&mut self, cx: &mut Context<Self>) {
        let (Some(d), Some(session)) = (self.directory.selected().cloned(), self.session.clone())
        else {
            return;
        };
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

    fn launch(&mut self, target: Target, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let (id, row_id) = match self.page {
            Page::Device => match self.directory.selected() {
                Some(d) if d.online != Some(false) => (d.id.clone(), d.row_id),
                _ => return,
            },
            Page::Assist => (self.remote.read(cx).value().trim().to_owned(), None),
            _ => return,
        };
        self.action(
            "正在打开远程入口",
            cx,
            move || launch::launch(&session.site, &session.guid, &id, row_id, target),
            move |v, _, _| {
                v.notice = if target == Target::Web {
                    "请在浏览器中核对账户和设备后继续"
                } else {
                    "请在原生客户端确认连接。若未弹出请求，请更新 Windows 安装版。"
                }
                .into();
            },
        );
    }
}
