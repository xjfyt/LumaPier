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

#[cfg(target_os = "windows")]
#[derive(IntoElement)]
struct PhoneDisplay;

#[cfg(target_os = "windows")]
impl RenderOnce for PhoneDisplay {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state("phone-display-check", cx, |_, _| None::<String>);
        let check = Button::new("check-phone-display")
            .h(px(30.))
            .rounded(px(15.))
            .label("检查副屏")
            .on_click(window.listener_for(&state, |result, _, _, cx| {
                *result = Some(match crate::second_display::choices() {
                    Ok(choices) => {
                        let labels = choices.iter().map(|s| s.label()).collect::<Vec<_>>();
                        format!("检查结果　{}", labels.join("、"))
                    }
                    Err(message) => message,
                });
                cx.notify();
            }));
        card()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("把手机或平板用作副屏"))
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
            .child("在手机「连接电脑」中登录同一站点和账号，找到这台电脑，点「副屏」。")
            .child("在电脑上核对请求，选择扩展屏并点「仅允许本次」。把窗口拖到所选屏幕，手机即可查看。")
            .child(hint("新建虚拟副屏需要已启用的 RustDeskIddDriver。LumaPier 不会安装驱动，连接结束后只移除本次新建的屏幕。"))
            .when_some(state.read(cx).clone(), |panel, result| {
                panel.child(hint(result).text_color(rgb(INK)))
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
        let id = cx.entity_id();
        cx.observe_displays(move |_, app| app.notify(id))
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
                    .on_click(cx.listener(|_, _, _, cx| cx.notify())),
            )
    }

    pub(super) fn displays_page(&self, _cx: &Context<Self>) -> Div {
        let panel = v_flex()
            .flex_none()
            .gap(px(16.))
            .text_color(rgb(INK))
            .child(layout::DisplayMap);
        #[cfg(windows)]
        let panel = panel.child(PhoneDisplay);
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
