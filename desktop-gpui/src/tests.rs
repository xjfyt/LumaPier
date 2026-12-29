use super::{Desktop, Directory, Page, Requests, account, permissions};
use account::fixture;
use gpui_kit::{
    AnyWindowHandle, AppContext, HeadlessAppContext, PlatformHeadlessRenderer, px, size,
};
use std::{sync::Arc, time::Duration};

#[test]
fn late_completion_cannot_cancel_a_new_request() {
    let mut gate = Requests::default();
    let old = gate.start("登录").unwrap();
    assert!(gate.start("重复登录").is_none());
    gate.invalidate();
    let current = gate.start("刷新").unwrap();
    assert!(!gate.finish(old));
    assert_eq!(gate.label, Some("刷新"));
    assert!(gate.finish(current));
    assert!(!gate.finish(current));
}

#[test]
fn filter_and_favorites_are_scoped_to_current_directory() {
    let mut directory = Directory::default();
    let mut first = fixture("123", "Notebook", "Windows", Some(true));
    first.alias = "轻薄本".into();
    let second = fixture("456", "家用", "Linux", None);
    directory.replace(vec![
        fixture("789", "备用", "Android", Some(false)),
        second.clone(),
        first.clone(),
    ]);
    directory.selected = Some(first.id.clone());
    directory.local_stars.insert(first.id.clone());
    assert_eq!(directory.matching(" NOTE ", false), [0]);
    assert_eq!(directory.matching("轻薄", false), [0]);
    assert_eq!(directory.matching("5", false), [1]);
    assert_eq!(directory.matching("andro", false), [2]);
    assert_eq!(directory.matching("家", false), [1]);
    assert_eq!(directory.matching("", true), [0]);
    let mut synced = first.clone();
    synced.favorite = Some(false);
    assert!(!directory.star(&synced));
    directory.replace(vec![second]);
    assert!(directory.selected.is_none());
    assert!(!directory.star(&first));
}

#[test]
#[ignore = "需要本机 GPU 和中文字体，不连接服务器"]
fn offline_screens() {
    render_gallery(920, 680);
    render_gallery(740, 560);
    render_gallery(960, 620);
}

fn render_gallery(width: u32, height: u32) {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
        || {
            #[cfg(target_os = "macos")]
            {
                let renderer = gpui_macos::metal_renderer::MetalHeadlessRenderer::new();
                Ok(Some(Box::new(renderer) as Box<dyn PlatformHeadlessRenderer>))
            }
            #[cfg(not(target_os = "macos"))]
            gpui_wgpu::WgpuHeadlessRenderer::new()
                .map(|r| Some(Box::new(r) as Box<dyn PlatformHeadlessRenderer>))
        },
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(super::ui::apply_theme);
    let window = cx
        .open_window(size(px(width as f32), px(height as f32)), |window, cx| {
            cx.new(|cx| Desktop::new(window, cx))
        })
        .unwrap();
    let handle: AnyWindowHandle = window.into();
    let out = std::env::temp_dir().join(format!("lumapier-screens-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&out).unwrap();
    println!("离线预览 {width} {}", out.display());
    for (name, page) in [
        ("first-site", Page::Login),
        ("login", Page::Login),
        ("login-network", Page::Settings),
        ("devices", Page::Directory),
        ("guide", Page::Directory),
        ("detail", Page::Device),
        ("favorites", Page::Favorites),
        ("recent", Page::Recent),
        ("assist", Page::Assist),
        ("assist-android", Page::Assist),
        ("local", Page::Local),
        ("sessions", Page::Sessions),
        ("settings", Page::Settings),
        ("security", Page::Settings),
        ("mac-access", Page::Settings),
        ("mac-local", Page::Local),
        ("keyboard", Page::Settings),
        ("network", Page::Settings),
        ("displays", Page::Displays),
        ("stale", Page::Directory),
        ("empty", Page::Directory),
        ("local-empty", Page::Local),
    ] {
        window
            .update(&mut cx, |v, w, cx| {
                if page == Page::Login {
                    v.settings.reduce_motion = true;
                    let site = if name == "first-site" {
                        ""
                    } else {
                        "https://example.org"
                    };
                    v.site.update(cx, |input, cx| input.set_value(site, w, cx));
                } else if name == "login-network" {
                    v.open_network(cx);
                    return;
                } else if v.session.is_none() {
                    v.local_name = "本机工作站".into();
                    v.session = Some(account::fixture_session());
                    v.directory_pending = false;
                    v.local_peer = Some(fixture("1234567890", "本机工作站", "Windows", Some(true)));
                    v.live.id = "1234567890".into();
                    v.live.ready = true;
                    v.live.tools = true;
                    v.live.catalog = true;
                    v.live.allow =
                        v.settings.allow_account && cfg!(any(windows, target_os = "macos"));
                    v.directory.replace(vec![
                        fixture("1001001234", "设计工作站", "Windows", Some(true)),
                        fixture("2002002345", "MacBook Air", "macOS", Some(true)),
                        fixture("3003003456", "客厅平板", "Android", None),
                        fixture("4004004567", "开发服务器", "Linux", Some(false)),
                    ]);
                    v.directory.selected = Some("1001001234".into());
                    v.recent.sync(v.session.as_ref(), &v.directory);
                    v.settings.remember_devices = false;
                    v.note_opened("2002002345", Some(1), super::Target::Web);
                    assert_eq!(v.recent.len_for_test(), 0);
                    v.settings.remember_devices = true;
                    v.note_opened("1001001234", Some(1), super::Target::Watch);
                    assert_eq!(v.recent.len_for_test(), 1);
                    v.favorite(cx);
                    v.directory.devices[0].favorite = Some(true);
                    assert_eq!(v.directory.matching("", true).len(), 1);
                }
                if name == "stale" {
                    v.sync_failed("连接超时".into(), cx);
                    assert_eq!(v.directory_error.as_deref(), Some("连接超时"));
                    assert!(v.directory_pending && v.directory.devices.len() == 4);
                    assert!(v.directory.devices.iter().all(|d| d.online.is_none()));
                } else if name == "empty" {
                    let local = v.local_peer.clone().unwrap();
                    v.apply_directory((local, vec![]), cx);
                    assert!(!v.directory_pending && v.directory.devices.is_empty());
                    assert!(v.directory_error.is_none());
                    v.listing = Default::default();
                }
                if name == "guide" {
                    v.add_device_guide(w, cx);
                } else if page == Page::Sessions {
                    let account = v.session.as_ref().unwrap();
                    v.sessions = vec![
                        account.fixture_login(1, "本机工作站", "Windows", true),
                        account.fixture_login(2, "客厅电脑", "macOS", false),
                    ];
                    v.page = page;
                } else {
                    v.go(page, cx);
                }
                if name == "assist-android" {
                    v.assist_guide = true;
                    v.remote
                        .update(cx, |input, cx| input.set_value("853 102 4679", w, cx));
                }
                v.mac_access = name.starts_with("mac-").then_some(permissions::Status {
                    major: 27,
                    supported: true,
                    installed: true,
                    ..Default::default()
                });
                if page == Page::Settings {
                    v.settings.show_tab_for_test(match name {
                        "security" | "mac-access" => 1,
                        "keyboard" => 2,
                        "network" => 3,
                        _ => 0,
                    });
                }
            })
            .unwrap();
        for _ in 0..5 {
            cx.update_window(handle, |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
            cx.run_until_parked();
            cx.advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
        let image = cx.capture_screenshot(handle).unwrap();
        assert!(image.width() >= width && image.height() >= height);
        assert!(
            image
                .pixels()
                .any(|p| p[0] < 60 && p[1] < 120 && p[2] < 150)
        );
        let snapshot = image::imageops::thumbnail(&image, width, height);
        snapshot.save(out.join(format!("{name}.png"))).unwrap();
        // Use fixed, flat surfaces rather than text or brand art. Retain the
        // failed capture above for inspection. Retina downsamples are distinct.
        if cfg!(windows) && image.width() == width && matches!(name, "detail" | "assist") {
            let inset = if width < 960 { 24 } else { 32 };
            let left = 249 + inset;
            let top = 100 + inset;
            for (x, y, rgb) in [
                (247, 180, [232, 234, 238]),
                (248, 180, [236, 238, 241]),
                (249, 180, [255, 255, 255]),
                (width / 2, 99, [236, 238, 241]),
                (width / 2, top, [226, 229, 234]),
                (left, 180, [226, 229, 234]),
                (width - inset - 1, 180, [226, 229, 234]),
            ] {
                let actual = snapshot.get_pixel(x, y);
                assert!(
                    actual.0[..3]
                        .iter()
                        .zip(rgb)
                        .all(|(&a, b)| a.abs_diff(b) <= 1),
                    "{name} {width}×{height} ({x}, {y}): {actual:?} vs {rgb:?}"
                );
            }
        }
    }
    window
        .update(&mut cx, |v, _, cx| {
            v.clear_session(cx);
            assert!(
                v.session.is_none()
                    && v.page == Page::Login
                    && v.directory_pending
                    && v.directory.devices.is_empty()
                    && v.directory.local_stars.is_empty()
            );
        })
        .unwrap();
}
