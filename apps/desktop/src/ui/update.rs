use super::*;
use crate::updates::{Command as UpdateCmd, Phase};
use rime_core::updates::CURRENT;

struct UpdateTip(Palette);

impl Render for UpdateTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        label(
            if cfg!(target_os = "macos") {
                "软件更新   ⇧⌘U"
            } else {
                "软件更新   Ctrl+Shift+U"
            },
            12.,
            self.0.window,
        )
        .bg(rgb(self.0.ink))
        .rounded_md()
        .px_3()
        .py_2()
        .shadow_sm()
    }
}

fn option(
    name: &'static str,
    cmd: UpdateCmd,
    on: bool,
    disabled: bool,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    afford(name, Action::Update(cmd), cx)
        .h(px(35.))
        .w_full()
        .flex_none()
        .justify_between()
        .when(disabled, |d| d.opacity(0.48).cursor_default())
        .child(label(name, 13., p.ink))
        .child(
            row()
                .w(px(34.))
                .h(px(20.))
                .rounded_full()
                .bg(rgb(if on { p.accent } else { p.hover }))
                .p(px(3.))
                .when(on, |d| d.justify_end())
                .child(div().rounded_full().size(px(14.)).bg(rgb(if on {
                    p.window
                } else {
                    p.muted
                }))),
        )
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.)
}

impl Reader {
    pub(super) fn updater_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.updates.has_update();
        tool("update", Action::Update(UpdateCmd::Open), active, p, cx)
            .relative()
            .tooltip(move |_, cx| cx.new(|_| UpdateTip(p)).into())
            .when(active, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .right(px(3.))
                        .size(px(7.))
                        .rounded_full()
                        .bg(rgb(p.accent)),
                )
            })
    }

    pub(super) fn update_notice(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let u = &self.updates;
        let tag = u.candidate.as_ref().map_or("", |item| item.tag());
        let text = match u.phase {
            Phase::Downloading => "正在下载更新".to_owned(),
            Phase::Ready => "已下载，重启后更新".to_owned(),
            _ => format!("发现新版 {tag}"),
        };
        row()
            .absolute()
            .right(px(14.))
            .bottom(px(14.))
            .occlude()
            .border_1()
            .border_color(rgb(p.rule))
            .bg(rgb(p.window))
            .shadow_md()
            .rounded(px(12.))
            .p_1()
            .gap_1()
            .max_w(self.viewport.width - px(28.))
            .child(
                afford("view-update", Action::Update(UpdateCmd::Open), cx)
                    .px_2()
                    .h(px(34.))
                    .gap_2()
                    .min_w_0()
                    .child(glyph("update", 17., p.accent))
                    .child(label(text, 13., p.ink).truncate().min_w_0())
                    .child(title("查看", 13., p.accent).flex_none()),
            )
            .child(tool(
                "close",
                Action::Update(UpdateCmd::Later),
                false,
                p,
                cx,
            ))
    }

    pub(super) fn update_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let u = &self.updates;
        let total = u.candidate.as_ref().map_or(0, |item| item.size());
        let version = u.candidate.as_ref().map_or("", |item| item.tag());
        let active = u.working();
        let (symbol, headline, detail) = match u.phase {
            Phase::Idle => (
                "update",
                "软件更新".into(),
                "从 GitHub Releases 获取新版".into(),
            ),
            Phase::Checking => (
                "sync",
                "正在检查更新…".into(),
                "正在连接 GitHub Releases".into(),
            ),
            Phase::Current => (
                "check",
                "已是最新版本".into(),
                if u.prefs.previews {
                    "已包含 Preview 预发布版"
                } else {
                    "当前只检查正式版"
                }
                .into(),
            ),
            Phase::Available => (
                "update",
                format!("可更新至 {version}"),
                format!("{} · 下载后手动重启", mb(total)),
            ),
            Phase::Downloading => (
                "update",
                "正在下载更新".into(),
                format!(
                    "{} / {}  ·  {}%",
                    mb(u.received()),
                    mb(total),
                    u.received().saturating_mul(100) / total.max(1)
                ),
            ),
            Phase::Ready => (
                "check",
                "更新已就绪".into(),
                format!("{version} · 校验通过"),
            ),
            Phase::Installing => (
                "sync",
                "正在重启更新…".into(),
                "正在保存进度并启动新版".into(),
            ),
            Phase::Failed => (
                "update",
                "暂时无法检查更新".into(),
                "你可以继续离线阅读".into(),
            ),
        };
        let height = (self.viewport.height - px(22.)).max(px(260.));
        let compact = height < px(415.);
        let width = (self.viewport.width - px(24.)).min(px(416.));
        let frame = col()
            .id("update-frame")
            .w(width)
            .max_h(height)
            .overflow_hidden()
            .rounded(px(18.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(p.rule))
            .p(px(if compact {
                12.
            } else if width < px(335.) {
                14.
            } else {
                20.
            }))
            .gap(px(if compact { 6. } else { 12. }))
            .bg(rgb(p.window))
            .occlude()
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .justify_between()
                    .child(title("软件更新", 17., p.ink))
                    .when(!u.installing(), |d| {
                        d.child(tool(
                            "close",
                            Action::Update(UpdateCmd::Close),
                            false,
                            p,
                            cx,
                        ))
                    }),
            );
        let mut card = col()
            .id("update-body")
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(if compact { 6. } else { 12. }))
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .gap(px(if compact { 8. } else { 12. }))
                    .child(
                        row()
                            .size(px(40.))
                            .flex_none()
                            .rounded_full()
                            .justify_center()
                            .bg(rgb(p.soft))
                            .child(glyph(symbol, 21., p.accent)),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(title(headline, 15., p.ink).w_full().truncate())
                            .child(label(detail, 12., p.muted).w_full().truncate()),
                    ),
            );
        if u.phase == Phase::Downloading {
            let fraction = (u.received() as f32 / total.max(1) as f32).clamp(0., 1.);
            card = card.child(
                div()
                    .w_full()
                    .flex_none()
                    .h(px(4.))
                    .bg(rgb(p.rule))
                    .rounded_full()
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative(fraction))
                            .bg(rgb(p.accent)),
                    ),
            );
        }
        if !u.error.is_empty() {
            card = card.child(
                label(
                    u.error.clone(),
                    13.,
                    if self.appearance.night {
                        0xffb3ab
                    } else {
                        0xae3d32
                    },
                )
                .flex_none(),
            );
        }
        if u.phase == Phase::Ready {
            card = card.child(
                label(
                    "重启前会保存阅读位置。请确认信任来自 GitHub 的预览包。",
                    12.,
                    p.muted,
                )
                .flex_none(),
            );
        }
        let settings = col()
            .w_full()
            .flex_none()
            .border_t_1()
            .border_b_1()
            .border_color(rgb(p.rule))
            .py(px(if compact { 0. } else { 6. }))
            .child(option(
                "每天自动检查",
                UpdateCmd::Automatic,
                u.prefs.automatic,
                active,
                p,
                cx,
            ))
            .child(option(
                "后台自动下载",
                UpdateCmd::Background,
                u.prefs.automatic && u.prefs.background,
                active || !u.prefs.automatic,
                p,
                cx,
            ))
            .child(option(
                "接收 Preview 预发布版",
                UpdateCmd::Previews,
                u.prefs.previews,
                active,
                p,
                cx,
            ));
        let mut controls = row()
            .w_full()
            .flex_none()
            .gap_1()
            .child(
                afford("release-page", Action::Update(UpdateCmd::Details), cx)
                    .h(px(30.))
                    .gap(px(4.))
                    .child(label("发布说明", 13., p.accent))
                    .child(glyph("external", 13., p.accent)),
            )
            .child(div().flex_1());
        if !u.installing() {
            if u.phase == Phase::Ready {
                controls = controls.child(
                    afford("locate-download", Action::Update(UpdateCmd::Reveal), cx)
                        .px_2()
                        .h(px(30.))
                        .child(label("显示文件", 13., p.muted)),
                );
            }
            let action = match u.phase {
                Phase::Checking | Phase::Installing => None,
                Phase::Ready => Some(("重启更新", UpdateCmd::Install)),
                Phase::Downloading => Some(("取消下载", UpdateCmd::Cancel)),
                Phase::Available => Some((
                    if u.error.is_empty() {
                        "下载更新"
                    } else {
                        "重新下载"
                    },
                    UpdateCmd::Download,
                )),
                Phase::Failed => Some(("重试", UpdateCmd::Check)),
                _ => Some(("检查更新", UpdateCmd::Check)),
            };
            if let Some((name, command)) = action {
                controls = controls.child(btn(name, "", Action::Update(command), true, p, cx));
            }
        }
        card = card.child(settings).child(
            row()
                .w_full()
                .flex_none()
                .justify_between()
                .child(label(
                    format!(
                        "{} · {CURRENT}",
                        if cfg!(feature = "online") {
                            "Online"
                        } else {
                            "Offline"
                        }
                    ),
                    12.,
                    p.faint,
                ))
                .when(u.candidate.is_some() && !active, |d| {
                    d.child(
                        afford("recheck", Action::Update(UpdateCmd::Check), cx)
                            .px_1()
                            .py_1()
                            .child(label("重新检查", 12., p.accent)),
                    )
                }),
        );
        let card = frame.child(card).child(controls);
        div()
            .id("updates-layer")
            .absolute()
            .inset_0()
            .bg(rgba(0x070d1e62))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.update_action(UpdateCmd::Close, cx);
                }),
            ))
            .child(card)
    }
}
