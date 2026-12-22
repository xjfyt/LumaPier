//! Local display inventory and system-assisted wireless projection.
//! A display is not a remote device. No account or discovery request is involved.
mod layout;

use super::{
    Desktop,
    ui::{BLUE, INK, LINE, MUTED, glyph, hint, title},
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
    v_flex()
        .flex_none()
        .gap_3()
        .px_5()
        .py_4()
        .rounded_lg()
        .border_1()
        .border_color(rgb(LINE))
        .bg(white())
}

fn heading(text: &'static str) -> Div {
    div()
        .text_size(px(16.))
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
            .rounded_md()
            .border_1()
            .border_b_2()
            .border_color(rgb(0xc8daf5))
            .bg(rgb(0xf3f8ff))
            .text_color(rgb(BLUE))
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
fn instructions() -> Div {
    let display_settings = Button::new("display-settings")
        .icon(Glyph::ExternalLink)
        .label("显示设置")
        .on_click(|_, _, cx| cx.open_url("ms-settings:display"));
    let projection_settings = Button::new("projection-settings")
        .icon(Glyph::ExternalLink)
        .label("投影到此电脑")
        .on_click(|_, _, cx| cx.open_url("ms-settings:project"));

    let send = card()
        .child(
            h_flex()
                .gap_2()
                .child(heading("扩展这台电脑的桌面"))
                .child(div().flex_1())
                .child(display_settings),
        )
        .child(hint(
            "两端需支持 Miracast。打开 Wi-Fi，并让接收端处于可投影状态。",
        ))
        .child(shortcut("K", "选择无线显示器，在接收端确认连接。"))
        .child(shortcut("P", "选择「扩展」，将窗口拖到副屏。"))
        .child(hint("如果左右位置颠倒，可在显示设置中拖动屏幕调整排列。"));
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

    pub(super) fn displays_page(&self, cx: &Context<Self>) -> Div {
        v_flex()
            .gap_4()
            .text_color(rgb(INK))
            .child(
                h_flex()
                    .child(title("显示器布局"))
                    .child(div().flex_1())
                    .child(
                        Button::new("refresh-displays")
                            .ghost()
                            .icon(Glyph::RefreshCw)
                            .label("刷新显示器")
                            .on_click(cx.listener(|_, _, _, cx| cx.notify())),
                    ),
            )
            .child(layout::DisplayMap)
            .child(instructions())
            .child(
                h_flex().gap_2().child(glyph(Glyph::Info, MUTED)).child(
                    hint("这里显示系统识别的屏幕。LumaPier 暂不支持将手机或平板用作副屏。")
                        .flex_1()
                        .min_w_0(),
                ),
            )
    }
}
