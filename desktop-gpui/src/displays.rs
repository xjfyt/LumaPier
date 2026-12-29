//! Local display inventory, phone display preflight and system projection.
mod layout;

use super::{
    Desktop,
    ui::{self, BLUE, INK, MUTED, glyph, hint, title},
};
use gpui_kit::{
    component::{
        IconName as Glyph,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};

fn card() -> Div {
    ui::panel().flex_none().gap(px(12.))
}

fn heading(text: &'static str) -> Div {
    div()
        .text_size(px(16.))
        .line_height(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

#[cfg(target_os = "windows")]
fn shortcut(letter: &'static str, description: &'static str) -> Div {
    let key = |value: &'static str| {
        div()
            .min_w(px(26.))
            .h(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .px_2()
            .rounded(px(6.))
            .border_1()
            .border_b_2()
            .border_color(rgb(ui::LINE))
            .bg(rgb(ui::WASH))
            .text_color(rgb(INK))
            .font_weight(FontWeight::SEMIBOLD)
            .child(value)
    };
    h_flex()
        .gap_3()
        .child(
            h_flex()
                .flex_none()
                .w(px(98.))
                .gap_1()
                .child(key("Win"))
                .child(hint("+"))
                .child(key(letter)),
        )
        .child(div().min_w_0().flex_1().child(description))
}

struct RefreshDisplays;
impl EventEmitter<RefreshDisplays> for Desktop {}

#[cfg(windows)]
#[derive(Clone, Default)]
struct Outputs {
    screens: Vec<(DisplayId, i32, i32)>,
    virtual_available: bool,
}

#[cfg(windows)]
impl Outputs {
    fn check() -> Result<Self, String> {
        use crate::second_display::Selection;
        let mut outputs = Self::default();
        for choice in crate::second_display::choices()? {
            match choice {
                Selection::Existing(screen) => {
                    outputs.screens.push((
                        DisplayId::new(screen.monitor_id()),
                        screen.width,
                        screen.height,
                    ));
                }
                Selection::Virtual => outputs.virtual_available = true,
            }
        }
        Ok(outputs)
    }

    fn summary(&self) -> String {
        match (self.screens.len(), self.virtual_available) {
            (0, true) => "可新建虚拟副屏".into(),
            (count, true) => format!("{count} 块扩展屏可用，也可新建虚拟副屏"),
            (count, false) => format!("{count} 块扩展屏可用"),
        }
    }

    fn description(&self, id: DisplayId, primary: bool) -> String {
        if primary {
            return if self.screens.is_empty() {
                "主屏不会共享，请在收到请求时选择「新建虚拟副屏」。"
            } else {
                "主屏不会共享，点其他屏幕的编号可查看是否可用。"
            }
            .into();
        }
        match self.screens.iter().find(|(screen, ..)| *screen == id) {
            Some((_, w, h)) => format!("此扩展屏可用 · 实际分辨率 {w} × {h}"),
            None => "此屏幕不可用，请在显示设置中检查扩展模式。".into(),
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
struct Preflight {
    result: Option<Result<Outputs, String>>,
    expanded: bool,
}

#[cfg(windows)]
#[derive(IntoElement)]
struct PhoneDisplay(Entity<Desktop>);

#[cfg(target_os = "windows")]
impl RenderOnce for PhoneDisplay {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(
            "phone-display-check",
            cx,
            |_, cx: &mut Context<Preflight>| {
                // Recheck only while this page is open and after an explicit first check.
                cx.subscribe(&self.0, |view, _, _: &RefreshDisplays, cx| {
                    if view.result.is_some() {
                        view.result = Some(Outputs::check());
                        cx.notify();
                    }
                })
                .detach();
                Preflight::default()
            },
        );
        let view = state.read(cx);
        let (icon, color, background, summary) = match &view.result {
            Some(Ok(outputs)) => (Glyph::CircleCheck, 0x087355, 0xeaf8f3, outputs.summary()),
            Some(Err(reason)) => (Glyph::Info, 0x884612, 0xfff5e8, reason.clone()),
            None => (
                Glyph::Info,
                0x205cb9,
                0xeff5ff,
                "检查可用扩展屏，主屏不会共享".into(),
            ),
        };
        let check = Button::new("check-phone-display")
            .h(px(30.))
            .rounded(px(15.))
            .when(view.result.is_none(), |button| button.primary())
            .label(if view.result.is_none() {
                "检查副屏"
            } else {
                "重新检查"
            })
            .on_click(window.listener_for(&state, |view, _, _, cx| {
                view.result = Some(Outputs::check());
                cx.notify();
            }));
        let help = Button::new("phone-display-help")
            .ghost()
            .icon(if view.expanded {
                Glyph::ChevronUp
            } else {
                Glyph::ChevronDown
            })
            .label(if view.expanded {
                "收起"
            } else {
                "使用说明"
            })
            .on_click(window.listener_for(&state, |view, _, _, cx| {
                view.expanded = !view.expanded;
                cx.notify();
            }));
        let next_step = if matches!(view.result, Some(Err(_))) {
            "更改显示设置后，点「重新检查」。"
        } else {
            "在手机上点电脑名称，选择「副屏」。"
        };
        let status = h_flex()
            .gap_2()
            .px_3()
            .py_2()
            .rounded(px(8.))
            .bg(rgb(background))
            .child(glyph(icon, color))
            .child(hint(summary).min_w_0().flex_1().text_color(rgb(color)));
        let phone = card()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("手机与平板副屏"))
                    .child(div().flex_1())
                    .child(check)
                    .child(
                        Button::new("phone-display-settings")
                            .h(px(30.))
                            .rounded(px(15.))
                            .icon(Glyph::ExternalLink)
                            .label("显示设置")
                            .on_click(|_, _, cx| cx.open_url("ms-settings:display")),
                    ),
            )
            .child(status)
            .child(h_flex().gap_2().child(hint(next_step).min_w_0().flex_1()).child(help))
            .when(view.expanded, |panel| {
                panel.child(hint("手机进入「连接电脑」，登录同一站点和账号。电脑收到请求后，选择独立扩展屏，点「仅允许本次」，再把窗口拖到所选屏幕。"))
                    .child(hint("主屏、复制屏和重叠屏不可用。新建虚拟副屏需要已启用的 RustDeskIddDriver。应用不会安装驱动，断开时只尝试移除本次新建的屏幕。"))
            });
        v_flex()
            .flex_none()
            .gap_4()
            .child(phone)
            .child(layout::DisplayMap {
                outputs: view
                    .result
                    .as_ref()
                    .and_then(|result| result.as_ref().ok())
                    .cloned(),
            })
    }
}

#[cfg(target_os = "windows")]
fn instructions() -> Div {
    let display_settings = Button::new("display-settings")
        .h(px(30.))
        .rounded(px(15.))
        .icon(Glyph::ExternalLink)
        .label("显示设置")
        .on_click(|_, _, cx| cx.open_url("ms-settings:display"));
    let projection_settings = Button::new("projection-settings")
        .h(px(30.))
        .rounded(px(15.))
        .icon(Glyph::ExternalLink)
        .label("投影到此电脑")
        .on_click(|_, _, cx| cx.open_url("ms-settings:project"));

    let send = card()
        .child(
            h_flex()
                .gap_2()
                .child(heading("连接无线显示器"))
                .child(div().flex_1())
                .child(display_settings),
        )
        .child(hint(
            "两端需支持 Miracast。请打开 Wi-Fi，让接收端允许投影。",
        ))
        .child(shortcut("K", "选择无线显示器，在接收端确认连接。"))
        .child(shortcut("P", "选择「扩展」，将窗口拖到副屏。"))
        .child(hint("可在「显示设置」中拖动屏幕，调整左右位置。"));
    let receive = card()
        .child(h_flex().gap_2()
            .child(heading("把这台电脑用作副屏"))
            .child(div().flex_1())
            .child(projection_settings))
        .child(hint("按系统提示添加「无线显示器」可选功能，打开「无线显示器」或「连接」应用，再从另一台电脑发起投影。"));
    v_flex().flex_none().gap_4().child(send).child(receive)
}

#[cfg(target_os = "macos")]
fn instructions() -> Div {
    card()
        .child(heading("通过「随航」扩展到 iPad"))
        .child(hint(
            "在支持随航的 Mac 和 iPad 上登录同一 Apple 账户，开启 Wi-Fi、蓝牙和接力。",
        ))
        .child(hint(
            "在 Mac 的「系统设置」中打开「显示器」，添加 iPad 并选择扩展显示。",
        ))
        .child(
            h_flex().child(
                Button::new("sidecar-guide")
                    .icon(Glyph::ExternalLink)
                    .label("查看 Apple 随航指南")
                    .on_click(|_, _, cx| cx.open_url("https://support.apple.com/zh-cn/102597")),
            ),
        )
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn instructions() -> Div {
    card()
        .child(heading("通过系统添加副屏"))
        .child(hint("无线投影取决于桌面环境、驱动和接收端支持。若系统已识别副屏，请在系统显示设置中选择扩展并调整位置。"))
}

impl Desktop {
    pub(super) fn observe_display_changes(cx: &Context<Self>) -> Subscription {
        let view = cx.weak_entity();
        cx.observe_displays(move |_, app| {
            let _ = view.update(app, |_, cx| Self::refresh_displays(cx));
        })
    }

    fn refresh_displays(cx: &mut Context<Self>) {
        cx.emit(RefreshDisplays);
        cx.notify();
    }

    pub(super) fn displays_heading(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .w_full()
            .child(title("显示器布局").text_size(px(16.)))
            .child(div().flex_1())
            .child(
                Button::new("refresh-displays")
                    .ghost()
                    .icon(Glyph::RefreshCw)
                    .label("刷新显示器")
                    .on_click(cx.listener(|_, _, _, cx| Self::refresh_displays(cx))),
            )
    }

    pub(super) fn displays_page(&self, _cx: &Context<Self>) -> Div {
        let panel = v_flex().flex_none().gap(px(16.)).text_color(rgb(INK));
        #[cfg(windows)]
        let panel = panel.child(PhoneDisplay(_cx.entity()));
        #[cfg(not(windows))]
        let panel = panel.child(layout::DisplayMap {});
        panel
            .child(
                v_flex()
                    .gap(px(8.))
                    .mt(px(8.))
                    .child(heading("系统投影"))
                    .child(
                        h_flex().gap_2().child(glyph(Glyph::Info, MUTED)).child(
                            hint("以下投影功能由操作系统提供，取决于两端的设备支持。")
                                .flex_1()
                                .min_w_0(),
                        ),
                    ),
            )
            .child(instructions())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{DisplayId, Outputs};

    #[test]
    fn preflight_distinguishes_existing_outputs_from_the_virtual_option() {
        let mut outputs = Outputs {
            virtual_available: true,
            ..Default::default()
        };
        assert_eq!(outputs.summary(), "可新建虚拟副屏");
        outputs.screens.push((DisplayId::new(2), 1080, 1920));
        assert_eq!(outputs.summary(), "1 块扩展屏可用，也可新建虚拟副屏");
        outputs.virtual_available = false;
        assert_eq!(outputs.summary(), "1 块扩展屏可用");
    }

    #[test]
    fn physical_size_is_only_shown_for_the_matching_independent_output() {
        let id = DisplayId::new(2);
        let outputs = Outputs {
            screens: vec![(id, 1080, 1920)],
            virtual_available: false,
        };
        assert!(outputs.description(id, false).contains("1080 × 1920"));
        assert!(outputs.description(id, true).contains("主屏不会共享"));
        assert!(
            outputs
                .description(DisplayId::new(3), false)
                .contains("不可用")
        );
    }
}
