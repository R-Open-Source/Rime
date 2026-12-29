use super::*;
use crate::sync::Command;

impl Reader {
    pub(super) fn account_footer(&self, footer: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let connected = self.sync.config.is_some();
        let text = if !connected {
            if self.sync.account.is_some() {
                "开启同步"
            } else {
                "登录 Reign"
            }
        } else if self.sync.active {
            "正在同步…"
        } else if self.sync.status.starts_with("待同步") {
            "重试同步"
        } else {
            "同步书库"
        };
        footer
            .child(
                afford("reign", Action::Reign(Command::Open), cx)
                    .min_w_0()
                    .flex_1()
                    .gap_2()
                    .p_2()
                    .rounded(px(8.))
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(glyph(
                        if connected { "sync" } else { "cloud" },
                        18.,
                        p.muted,
                    ))
                    .child(label(text, 13., p.muted).truncate()),
            )
            .when(connected, |d| {
                d.child(
                    afford("reign-account", Action::Reign(Command::Account), cx)
                        .p_2()
                        .rounded(px(8.))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(label("账号", 12., p.muted)),
                )
            })
    }

    pub(super) fn account_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let state = &self.sync;
        let compact = self.viewport.width < px(420.) || self.viewport.height < px(370.);
        let width = (self.viewport.width - px(24.)).min(px(432.));
        let mut content = col()
            .id("account-frame")
            .w(width)
            .max_h(self.viewport.height - px(24.))
            .overflow_y_scroll()
            .bg(rgb(p.window))
            .border_1()
            .border_color(rgb(p.rule))
            .rounded(px(18.))
            .shadow_lg()
            .occlude()
            .p(px(if compact { 14. } else { 20. }))
            .gap(px(if compact { 8. } else { 14. }))
            .child(
                row()
                    .flex_none()
                    .gap_2()
                    .child(glyph("cloud", 20., p.accent))
                    .child(title("Reign", 18., p.ink))
                    .child(div().flex_1())
                    .child(tool("close", Action::Reign(Command::Close), false, p, cx)),
            );
        let mut actions = row().flex_none().justify_end().gap_1();
        if let Some(account) = &state.account {
            let enabled = state.config.is_some();
            let status = if enabled {
                state.status.as_str()
            } else {
                "已登录 · 书库同步已关闭"
            };
            content=content.child(col().flex_none().bg(rgb(p.soft)).p_3().gap_1().rounded(px(10.))
                .child(title(account.name.clone(),15.,p.ink).truncate())
                .child(label(account.issuer.clone(),12.,p.faint).truncate())
                .child(label(status.to_owned(),13.,p.accent)))
                .child(label(if enabled {"暂停后，书籍、书签和阅读记录仍会保留在本机。"}
                else {"开启后会合并个人书库，上传和下载原书、进度、书签、划线和批注。改名、移入最近删除和恢复也会同步。"},13.,p.muted).flex_none());
            content = content
                .child(
                    afford("reign-remember", Action::Reign(Command::Remember), cx)
                        .w_full()
                        .flex_none()
                        .py_1()
                        .gap_2()
                        .child(
                            row()
                                .size(px(18.))
                                .flex_none()
                                .justify_center()
                                .rounded(px(5.))
                                .border_1()
                                .border_color(rgb(if state.remembered {
                                    p.accent
                                } else {
                                    p.faint
                                }))
                                .when(state.remembered, |d| {
                                    d.bg(rgb(p.accent)).child(glyph("check", 14., p.window))
                                }),
                        )
                        .child(label("在这台设备保持登录", 13., p.ink)),
                )
                .when(!state.error.is_empty(), |d| {
                    d.child(label(state.error.clone(), 13., p.accent).flex_none())
                });
            if !state.active && !state.saving {
                actions = actions
                    .child(btn(
                        "退出登录",
                        "",
                        Action::Reign(Command::Logout),
                        false,
                        p,
                        cx,
                    ))
                    .child(btn(
                        if enabled {
                            "暂停同步"
                        } else {
                            "开启同步"
                        },
                        "",
                        Action::Reign(if enabled {
                            Command::Pause
                        } else {
                            Command::Enable
                        }),
                        true,
                        p,
                        cx,
                    ));
            }
        } else if state.login.is_some() {
            content = content
                .child(title("在浏览器中确认登录", 16., p.ink).flex_none())
                .child(label("确认后回到这里，选择是否同步书库。", 13., p.muted).flex_none());
            actions = actions.child(btn(
                "取消登录",
                "",
                Action::Reign(Command::Close),
                false,
                p,
                cx,
            ));
        } else {
            content = content
                .child(
                    col()
                        .flex_none()
                        .gap_2()
                        .child(title("账号入口", 13., p.muted))
                        .child(
                            row()
                                .px_2()
                                .h(px(39.))
                                .w_full()
                                .rounded(px(9.))
                                .bg(rgb(p.field))
                                .border_1()
                                .border_color(rgb(p.accent))
                                .child(self.edit_line(
                                    &state.issuer,
                                    14.,
                                    "http://localhost:8780",
                                    p,
                                    cx,
                                )),
                        ),
                )
                .child(
                    label(
                        "使用本机 Reign Portal 或 HTTPS 账号地址。登录后可以单独开启书库同步。",
                        13.,
                        p.muted,
                    )
                    .flex_none(),
                )
                .when(!state.error.is_empty(), |d| {
                    d.child(label(state.error.clone(), 13., p.accent).flex_none())
                });
            actions = actions
                .child(btn(
                    "暂不登录",
                    "",
                    Action::Reign(Command::Close),
                    false,
                    p,
                    cx,
                ))
                .child(btn(
                    "浏览器登录",
                    "external",
                    Action::Reign(Command::Login),
                    true,
                    p,
                    cx,
                ));
        }
        div()
            .id("account-layer")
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
                    s.account_command(Command::Close, cx);
                }),
            ))
            .child(content.child(actions))
    }
}
