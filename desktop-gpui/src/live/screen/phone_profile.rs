use super::*;

fn edit(
    section: Section,
    change: impl Fn(&mut Profile) + 'static,
) -> impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) {
    move |v, _, cx| {
        // A delayed click must not apply a phone setting to a different flyout or host.
        if !v.live.modern || !v.live.android_host() || v.live.controls.section != Some(section) {
            return;
        }
        let mut profile = v.live.profile;
        change(&mut profile);
        let profile = v.live.session_profile(profile);
        set_profile(v, profile, cx);
    }
}

pub(super) fn body(v: &Desktop, section: Section, cx: &Context<Desktop>) -> Div {
    let p = v.live.profile;
    let body = v_flex().flex_none().w_full();
    match section {
        Display => body
            .child(note(format!("当前画面　{}", v.frame_size_label())))
            .child(separator())
            .child(note("传输分辨率 · 短边上限"))
            .children([900, 720, 540].into_iter().map(|height| {
                option(
                    ("phone-resolution", height as usize),
                    format!("{height} 像素"),
                    p.height == height,
                    cx,
                    edit(Display, move |p| p.height = height),
                )
            }))
            .child(separator())
            .child(note("画面等比缩放，长边最多 1600 像素。")),
        Quality => body
            .child(note("JPEG 画质"))
            .children(
                [
                    (95, "精细"),
                    (85, "超清"),
                    (72, "高清"),
                    (56, "流畅"),
                    (40, "省流"),
                ]
                .into_iter()
                .map(|(quality, name)| {
                    option(
                        ("phone-quality", quality as usize),
                        name,
                        p.quality == quality,
                        cx,
                        edit(Quality, move |p| p.quality = quality),
                    )
                }),
            )
            .child(separator())
            .child(note("帧率上限"))
            .children([15, 10, 5].into_iter().map(|fps| {
                option(
                    ("phone-fps", fps as usize),
                    format!("{fps} 帧 / 秒"),
                    p.fps == fps,
                    cx,
                    edit(Quality, move |p| p.fps = fps),
                )
            }))
            .child(option(
                ("phone-auto", 0),
                "网络拥堵时自动降帧",
                p.auto,
                cx,
                edit(Quality, |p| p.auto = !p.auto),
            ))
            .child(separator())
            .child(
                item(
                    "phone-reset",
                    crate::ui::BLUE,
                    cx,
                    edit(Quality, |p| *p = Profile::default()),
                )
                .child(menu_glyph(Glyph::RefreshCw, 17., INK))
                .child(label("恢复默认画质")),
            ),
        _ => return body,
    }
    .when_some(v.live.profile_notice, |b, message| b.child(note(message)))
}
