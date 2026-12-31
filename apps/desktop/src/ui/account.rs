use super::*;
use crate::sync::{Command, Field};

fn grouped(pin: &str) -> String {
    pin.as_bytes()
        .chunks(8)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join("  ")
}

fn option(
    text: &'static str,
    on: bool,
    cmd: Command,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    afford(text, Action::Reign(cmd), cx)
        .flex_none()
        .gap_2()
        .py_1()
        .child(
            row()
                .size(px(17.))
                .justify_center()
                .rounded(px(5.))
                .border_1()
                .border_color(rgb(if on { p.accent } else { p.faint }))
                .when(on, |d| {
                    d.bg(rgb(p.accent)).child(glyph("check", 14., p.window))
                }),
        )
        .child(label(text, 13., p.ink))
}

impl Reader {
    fn account_input(
        &self,
        field: Field,
        hint: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let input = self.sync.field(field);
        row()
            .px_3()
            .h(px(39.))
            .w_full()
            .rounded(px(9.))
            .flex_none()
            .bg(rgb(p.field))
            .border_1()
            .border_color(rgb(if input.editing { p.accent } else { p.rule }))
            .child(self.edit_line(input, 14., hint, p, cx))
    }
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
        let width = (self.viewport.width - px(24.)).min(px(456.));
        let frame = col()
            .id("account-frame")
            .w(width)
            .max_h(self.viewport.height - px(24.))
            .overflow_hidden()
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
        let mut content = col()
            .w_full()
            .min_h_0()
            .id(if state.review.is_some() {
                "reign-link"
            } else if state.login.is_some() {
                "reign-consent"
            } else if state.paired().is_some() {
                "reign-key"
            } else {
                "reign-input"
            })
            .overflow_y_scroll()
            .gap(px(if compact { 7. } else { 12. }));
        let mut actions = row().flex_none().flex_wrap().justify_end().gap_1();
        if let Some(account) = &state.account {
            let enabled = state.config.is_some();
            let status = if enabled {
                state.status.as_str()
            } else {
                "已登录 · 书库同步已关闭"
            };
            content=content.child(col().flex_none().bg(rgb(p.soft)).p_3().gap_1().rounded(px(10.))
                .child(title(account.name.clone(),15.,p.ink).truncate())
                .child(label(account.address().to_owned(),12.,p.faint).truncate())
                .child(label(status.to_owned(),13.,p.accent)))
                .child(label(if enabled {"暂停后，书籍、书签和阅读记录仍会保留在本机。"}
                else {"开启后会合并个人书库，上传和下载原书、进度、书签、划线和批注。改名、移入最近删除和恢复也会同步。"},13.,p.muted).flex_none());
            if account.renewable() {
                content = content.child(option(
                    "在这台设备保持登录",
                    state.remembered,
                    Command::Remember,
                    p,
                    cx,
                ));
            } else {
                content = content.child(
                    label(
                        "本次登录未申请离线授权。需要保持登录时，请重新登录并勾选。",
                        12.,
                        p.muted,
                    )
                    .flex_none(),
                );
            }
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
        } else if state.connecting || state.saving {
            content = content.child(label("正在连接 Reign…", 14., p.muted).flex_none());
            actions = actions.child(btn("取消", "", Action::Reign(Command::Close), false, p, cx));
        } else if let Some(link) = &state.review {
            content = content
                .child(
                    title(
                        if link.offer.is_empty() {
                            "核对服务器"
                        } else {
                            "核对设备入口"
                        },
                        15.,
                        p.ink,
                    )
                    .flex_none(),
                )
                .child(label(link.address.clone(), 13., p.ink).flex_none())
                .child(label("链接中的 SHA-256 指纹", 12., p.muted).flex_none())
                .child(
                    label(grouped(&link.fingerprint), 12., p.ink)
                        .line_height(px(19.))
                        .flex_none()
                        .bg(rgb(p.soft))
                        .p_2()
                        .rounded(px(7.)),
                )
                .child(
                    label(
                        "请确认这是管理员提供的链接，并独立核对指纹。确认后才会连接 Reign。",
                        13.,
                        p.muted,
                    )
                    .flex_none(),
                );
            actions = actions
                .child(btn("返回", "", Action::Reign(Command::Back), false, p, cx))
                .child(btn(
                    "确认并查看授权",
                    "",
                    Action::Reign(Command::Login),
                    true,
                    p,
                    cx,
                ));
        } else if let Some(login) = &state.login {
            let summary = col()
                .gap_1()
                .flex_none()
                .rounded(px(10.))
                .p_2()
                .bg(rgb(p.soft))
                .child(title(login.app.clone(), 14., p.ink).truncate())
                .child(label(login.address.clone(), 12., p.muted).truncate());
            let permissions = col().flex_none().gap_1().children(
                login
                    .permissions
                    .iter()
                    .map(|text| label(text.clone(), 12., p.ink).flex_none()),
            );
            content = content.child(summary);
            if compact {
                content = content
                    .child(self.account_input(Field::Username, "账号", p, cx))
                    .child(self.account_input(Field::Password, "密码", p, cx))
                    .child(title("本次授权", 12., p.muted).flex_none())
                    .child(permissions);
            } else {
                content = content
                    .child(permissions)
                    .child(self.account_input(Field::Username, "账号", p, cx))
                    .child(self.account_input(Field::Password, "密码", p, cx));
            }
            content = content.child(label("授权后仍需单独开启同步。", 12., p.muted).flex_none());
            actions = actions
                .child(btn("返回", "", Action::Reign(Command::Back), false, p, cx))
                .child(btn(
                    "登录并授权",
                    "",
                    Action::Reign(Command::Submit),
                    true,
                    p,
                    cx,
                ));
        } else {
            let paired = state.paired();
            content = content.child(
                row()
                    .w_full()
                    .gap_1()
                    .flex_none()
                    .p_1()
                    .rounded(px(10.))
                    .bg(rgb(p.field))
                    .children(
                        [
                            ("服务器直连", Command::Direct, paired.is_none()),
                            ("设备配对", Command::Pair, paired.is_some()),
                        ]
                        .map(|(text, cmd, selected)| {
                            afford(text, Action::Reign(cmd), cx)
                                .flex_1()
                                .justify_center()
                                .h(px(31.))
                                .rounded(px(7.))
                                .when(selected, |d| d.bg(rgb(p.window)).shadow_sm())
                                .child(title(text, 13., if selected { p.accent } else { p.muted }))
                        }),
                    ),
            );
            if let Some(info) = paired {
                content = content
                    .child(
                        row()
                            .gap_1()
                            .flex_none()
                            .child(title("设备公钥", 13., p.muted))
                            .child(div().flex_1())
                            .child(btn(
                                "复制公钥",
                                "",
                                Action::Reign(Command::CopyKey),
                                false,
                                p,
                                cx,
                            )),
                    )
                    .child(
                        label(info.public.clone(), 12., p.ink)
                            .truncate()
                            .flex_none(),
                    );
                if info.address.is_empty() {
                    content=content.child(label("请将公钥交给管理员，粘贴签发的配对文件内容，并从另一渠道核对配对指纹。设备私钥保存在系统凭据库。",12.,p.muted).flex_none());
                } else {
                    content = content
                        .child(
                            label(
                                if info.online {
                                    "在线目录 · 已配对"
                                } else {
                                    "离线入口 · 已配对"
                                },
                                13.,
                                p.accent,
                            )
                            .flex_none(),
                        )
                        .child(
                            label(info.address.clone(), 12., p.ink)
                                .truncate()
                                .flex_none(),
                        )
                        .child(
                            label(
                                "留空可使用已配对入口。更新文件时请重新输入配对指纹。",
                                12.,
                                p.muted,
                            )
                            .flex_none(),
                        );
                }
                content = content
                    .child(self.account_input(
                        Field::Invitation,
                        "粘贴配对 JSON 或设备专属链接",
                        p,
                        cx,
                    ))
                    .child(self.account_input(Field::Server, "永久 ID 或加密地址（可留空）", p, cx))
                    .child(self.account_input(Field::Pin, "管理员提供的配对指纹", p, cx));
                if state.confirm_forget {
                    content = content
                        .child(
                            label(
                                "移除此设备密钥后，需向管理员申请新的配对文件。",
                                12.,
                                p.muted,
                            )
                            .flex_none(),
                        )
                        .child(
                            row()
                                .flex_none()
                                .justify_end()
                                .child(btn(
                                    "取消",
                                    "",
                                    Action::Reign(Command::ForgetDevice),
                                    false,
                                    p,
                                    cx,
                                ))
                                .child(btn(
                                    "确认移除",
                                    "",
                                    Action::Reign(Command::ConfirmForget),
                                    false,
                                    p,
                                    cx,
                                )),
                        );
                } else {
                    content = content.child(
                        afford("unpair", Action::Reign(Command::ForgetDevice), cx)
                            .flex_none()
                            .child(label("移除设备配对", 12., p.muted)),
                    );
                }
            } else {
                content = content
                    .child(
                        col()
                            .flex_none()
                            .gap_2()
                            .child(title("服务器地址或连接链接", 13., p.muted))
                            .child(self.account_input(
                                Field::Server,
                                "route://主机或 IP:8788",
                                p,
                                cx,
                            )),
                    )
                    .child(
                        row()
                            .w_full()
                            .flex_none()
                            .justify_between()
                            .child(title("SHA-256 指纹", 13., p.muted))
                            .child(btn(
                                "查看服务器指纹",
                                "",
                                Action::Reign(Command::Probe),
                                false,
                                p,
                                cx,
                            )),
                    );
                if let Some((addr, pin)) = &state.fingerprint
                    && addr == state.field(Field::Server).value.trim()
                {
                    content = content.child(
                        label(grouped(pin), 12., p.ink)
                            .line_height(px(19.))
                            .flex_none()
                            .bg(rgb(p.soft))
                            .p_2()
                            .rounded(px(7.)),
                    );
                }
                content=content.child(self.account_input(Field::Pin,"粘贴管理员提供的 64 位指纹",p,cx))
                    .child(label("先核对管理员通过独立渠道提供的指纹，再输入账号密码。登录后可选择是否同步书库。",12.,p.muted).flex_none());
            }
            content = content.child(
                col()
                    .gap_1()
                    .flex_none()
                    .child(option(
                        "在这台设备保持登录",
                        state.remembered,
                        Command::Remember,
                        p,
                        cx,
                    ))
                    .child(option(
                        "仅使用 TCP",
                        state.tcp_only,
                        Command::OnlyTcp,
                        p,
                        cx,
                    )),
            );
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
                    if state.has_link() {
                        "核对链接"
                    } else {
                        "查看授权"
                    },
                    "right",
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
            .child(
                frame
                    .child(content)
                    .when(!state.error.is_empty(), |d| {
                        d.child(
                            label(state.error.clone(), 12., p.accent)
                                .max_h(px(38.))
                                .overflow_hidden()
                                .flex_none(),
                        )
                    })
                    .child(actions),
            )
    }
}
