use super::*;

#[derive(Clone, Copy)]
struct Palette {
    paper: u32,
    ink: u32,
    muted: u32,
    tint: u32,
    line: u32,
    accent: u32,
}
const DAY: Palette = Palette {
    paper: 0xf9f8f4,
    ink: 0x242b29,
    muted: 0x69716e,
    tint: 0xecefe9,
    line: 0xe0e3db,
    accent: 0x246451,
};
const NIGHT: Palette = Palette {
    paper: 0x1b2121,
    ink: 0xe7e6d9,
    muted: 0xa2b0ac,
    tint: 0x2a3633,
    line: 0x35403c,
    accent: 0x94d3b6,
};

fn button(
    label: impl Into<SharedString>,
    action: Action,
    primary: bool,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(label.clone())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px_3()
        .h(px(35.))
        .rounded_lg()
        .cursor_pointer()
        .bg(rgb(if primary { p.accent } else { p.paper }))
        .text_color(rgb(if primary { p.paper } else { p.ink }))
        .text_sm()
        .hover(move |s| s.bg(rgb(if primary { p.ink } else { p.tint })))
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| s.perform(action.clone(), w, cx)))
}

fn header(p: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px_6()
        .h(px(64.))
        .flex_none()
        .border_b_1()
        .border_color(rgb(p.line))
}
fn small(text: impl Into<SharedString>, p: Palette) -> Div {
    div().text_color(rgb(p.muted)).text_sm().child(text.into())
}
fn brand(p: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(2.))
                .child(div().w(px(9.)).h(px(21.)).rounded_tl_md().bg(rgb(p.accent)))
                .child(div().w(px(9.)).h(px(25.)).rounded_tr_md().bg(rgb(p.accent))),
        )
        .child(div().font_weight(FontWeight::BOLD).text_xl().child("rRead"))
}
fn cover(title: &str, comic: bool) -> Div {
    let colors = [0x315b51, 0x344864, 0x995747, 0x48576b, 0x735c45];
    let color = colors[title.bytes().map(|b| b as usize).sum::<usize>() % colors.len()];
    div()
        .flex_none()
        .w(px(52.))
        .h(px(69.))
        .bg(rgb(color))
        .rounded_r_md()
        .flex()
        .flex_col()
        .justify_between()
        .p_2()
        .border_l_4()
        .border_color(gpui::rgba(0x00000022))
        .text_color(rgb(0xfdf7e7))
        .child(
            div()
                .text_xl()
                .child(title.chars().next().unwrap_or('书').to_string()),
        )
        .child(
            div()
                .w(px(if comic { 24. } else { 16. }))
                .h(px(2.))
                .bg(rgb(0xf3ce93)),
        )
}
impl Reader {
    fn shelf(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let bar = header(p).child(brand(p)).child(
            div()
                .flex()
                .gap_2()
                .child(button(
                    if self.sync.config.is_some() {
                        "同步书库"
                    } else {
                        "连接服务器"
                    },
                    Action::Sync,
                    false,
                    p,
                    cx,
                ))
                .child(button(
                    if self.night { "日间" } else { "夜间" },
                    Action::Night,
                    false,
                    p,
                    cx,
                ))
                .child(button("＋  导入书籍", Action::Pick, true, p, cx)),
        );
        let mut body = div().flex().flex_col().size_full().child(bar);
        if let Some(cfg) = &self.sync.pending {
            body = body.child(
                div()
                    .p_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(rgb(p.tint))
                    .child(div().flex_1().text_sm().child(format!(
                        "本次启动期间，将全部原书、进度和书签同步到 {}",
                        cfg.server
                    )))
                    .child(button("取消", Action::Cancel, false, p, cx))
                    .child(button("确认同步", Action::Accept, true, p, cx)),
            );
        }
        if self.books.is_empty() {
            let illustration = div()
                .flex()
                .items_end()
                .gap(px(5.))
                .child(
                    div()
                        .w(px(28.))
                        .h(px(92.))
                        .rounded_md()
                        .bg(rgb(0x2a5b4d))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .p_1()
                        .child(div().h(px(2.)).mt_2().bg(rgb(0xe0c383)))
                        .child(div().h(px(2.)).mb_2().bg(rgb(0xe0c383))),
                )
                .child(div().w(px(20.)).h(px(77.)).rounded_md().bg(rgb(0xb5644f)))
                .child(
                    div()
                        .w(px(31.))
                        .h(px(105.))
                        .rounded_md()
                        .bg(rgb(0x354660))
                        .flex()
                        .p_2()
                        .items_end()
                        .child(
                            div()
                                .w_full()
                                .h(px(9.))
                                .border_y_1()
                                .border_color(rgb(0xf2ce8a)),
                        ),
                )
                .child(div().w(px(17.)).h(px(85.)).rounded_md().bg(rgb(0xc39855)));
            let empty = div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_4()
                .pb_10()
                .child(illustration)
                .child(
                    div()
                        .mt_3()
                        .text_3xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("从一本书开始"),
                )
                .child(small("把 TXT、EPUB、CBZ 或图片 ZIP 拖到这里", p))
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .mt_3()
                        .child(button("选择文件", Action::Pick, true, p, cx))
                        .child(button("试读《末班渡船》", Action::Demo, false, p, cx)),
                );
            return body.child(empty);
        }
        let mut sub = div().flex().gap_1();
        for (n, label) in ["全部", "小说", "漫画"].into_iter().enumerate() {
            sub = sub.child(button(
                label,
                Action::Filter(n as u8),
                self.filter == n as u8,
                p,
                cx,
            ));
        }
        let mut list = div()
            .id("library")
            .overflow_y_scroll()
            .flex_1()
            .px_10()
            .pb_8();
        let mut count = 0;
        for (i, b) in self
            .books
            .iter()
            .enumerate()
            .filter(|(_, b)| self.filter == 0 || b.comic() == (self.filter == 2))
        {
            let id = b.id.clone();
            count += 1;
            let detail = if b.conflict.is_some() {
                "有两处阅读进度".to_string()
            } else if !b.dirty && b.revision == 0 {
                "未读".into()
            } else if b.comic() {
                format!("第 {} / {} 页", b.position.part + 1, b.parts)
            } else {
                format!("第 {} / {} 节", b.position.part + 1, b.parts)
            };
            let row = div()
                .id(("book", i))
                .w_full()
                .flex()
                .items_center()
                .py_4()
                .px_3()
                .gap_5()
                .border_b_1()
                .border_color(rgb(p.line))
                .cursor_pointer()
                .hover(move |r| r.bg(rgb(p.tint)))
                .child(cover(&b.title, b.comic()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .truncate()
                                .text_lg()
                                .font_weight(FontWeight::MEDIUM)
                                .child(b.title.clone()),
                        )
                        .child(small(
                            if b.bytes < 1048576 {
                                format!(
                                    "{}    ·    {:.1} KiB",
                                    b.format.to_uppercase(),
                                    b.bytes as f64 / 1024.
                                )
                            } else {
                                format!(
                                    "{}    ·    {:.2} MiB",
                                    b.format.to_uppercase(),
                                    b.bytes as f64 / 1048576.
                                )
                            },
                            p,
                        )),
                )
                .child(small(detail, p))
                .child(
                    div()
                        .text_color(rgb(p.accent))
                        .child(if b.dirty || b.revision != 0 {
                            "继续阅读  →"
                        } else {
                            "开始阅读  →"
                        }),
                )
                .on_click(
                    cx.listener(move |s, _, w, cx| s.perform(Action::Open(id.clone()), w, cx)),
                );
            list = list.child(row);
        }
        if count == 0 {
            list = list.child(small("这个分类里暂时没有书。", p));
        }
        body = body
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .px_10()
                    .pt_8()
                    .pb_5()
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_3()
                            .child(
                                div()
                                    .text_3xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("我的书架"),
                            )
                            .child(small(format!("{count} 本"), p)),
                    )
                    .child(sub),
            )
            .child(list);
        body
    }

    fn reading_view(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let marked = r.marks.iter().any(|m| m.position == r.page.position);
        let mut tools = div().flex().items_center().gap_1();
        if !r.book.comic() {
            tools = tools
                .child(button("A−", Action::Size(-2), false, p, cx))
                .child(button("A＋", Action::Size(2), false, p, cx));
        }
        tools = tools
            .child(button(
                if self.night { "日间" } else { "夜间" },
                Action::Night,
                false,
                p,
                cx,
            ))
            .child(button(
                if marked { "移除书签" } else { "加书签" },
                Action::Mark,
                marked,
                p,
                cx,
            ));
        let bar = header(p)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(button("‹  书架", Action::Home, false, p, cx))
                    .child(button("目录", Action::Panel, self.panel, p, cx)),
            )
            .child(div().mx_3().truncate().child(r.book.title.clone()))
            .child(tools);
        let mut view = div().size_full().flex().flex_col().child(bar);
        if let Some(other) = r.book.conflict {
            view = view.child(
                div()
                    .bg(rgb(p.tint))
                    .px_5()
                    .py_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(format!(
                        "另一台设备停在第 {} 节，第 {} 个字符附近",
                        other.part + 1,
                        other.offset + 1
                    ))
                    .child(button("保留本机", Action::Resolve(true), false, p, cx))
                    .child(button("使用远端", Action::Resolve(false), true, p, cx)),
            );
        }
        let mut middle = div().flex().flex_1().min_h_0();
        if self.panel {
            let mut side = div()
                .id("toc")
                .w(px(240.))
                .flex_none()
                .h_full()
                .overflow_y_scroll()
                .p_4()
                .bg(rgb(p.tint))
                .child(small("书签", p));
            if r.marks.is_empty() {
                side = side.child(div().py_2().text_sm().child("暂无书签"));
            }
            for (i, m) in r.marks.iter().enumerate() {
                let at = m.position;
                side = side.child(
                    div()
                        .id(("mark", i))
                        .py_2()
                        .text_sm()
                        .truncate()
                        .cursor_pointer()
                        .text_color(rgb(p.accent))
                        .child(m.label.replace('\n', " "))
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.perform(Action::Jump(at), w, cx)),
                        ),
                );
            }
            side = side.child(div().mt_5().mb_2().child(small("目录", p)));
            for (i, title) in &r.toc {
                let part = *i;
                side = side.child(
                    div()
                        .id(("part", part as usize))
                        .p_2()
                        .truncate()
                        .text_sm()
                        .rounded_md()
                        .cursor_pointer()
                        .when(part == r.page.position.part, |d| {
                            d.bg(rgb(p.paper)).text_color(rgb(p.accent))
                        })
                        .hover(move |d| d.bg(rgb(p.paper)))
                        .child(format!("{}    {title}", part + 1))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.perform(Action::Jump(Location { part, offset: 0 }), w, cx)
                        })),
                );
            }
            middle = middle.child(side);
        }
        let mut canvas = div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .px_8()
            .pt_4();
        if let Some(image) = r.image.as_ref() {
            canvas = canvas.child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            let label = small(r.page.label.clone(), p).truncate().max_w_full();
            canvas = canvas.child(label).child(
                div()
                    .id(("page", r.page.position.offset as usize))
                    .mt_5()
                    .w_full()
                    .max_w(px(780.))
                    .flex_1()
                    .overflow_y_scroll()
                    .text_size(px(self.font as f32))
                    .line_height(px(self.font as f32 * 1.85))
                    .child(r.page.text.clone()),
            );
        }
        let mut footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px_8()
            .h(px(62.))
            .flex_none();
        let nav = |label, action, enabled, cx: &mut Context<Self>| {
            if enabled {
                button(label, action, false, p, cx).into_any_element()
            } else {
                small(label, p).opacity(0.55).into_any_element()
            }
        };
        let progress = if r.book.comic() {
            format!("{}  /  {} 页", r.page.position.part + 1, r.book.parts)
        } else {
            format!(
                "第 {} 节   ·   {:.1}%",
                r.page.position.part + 1,
                100. * r.page.fraction
            )
        };
        footer = footer
            .child(nav("←  上一页", Action::Prev, r.page.prev.is_some(), cx))
            .child(small(progress, p))
            .child(nav("下一页  →", Action::Next, r.page.next.is_some(), cx));
        view.child(middle.child(canvas))
            .child(
                div().w_full().h(px(2.)).bg(rgb(p.line)).child(
                    div()
                        .w(relative(r.page.fraction))
                        .h_full()
                        .bg(rgb(p.accent)),
                ),
            )
            .child(footer)
    }
}

impl Render for Reader {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.stale.drain(..) {
            let _ = w.drop_image(image);
        }
        let p = if self.night { NIGHT } else { DAY };
        let layout = self.layout(w);
        if let Some(r) = self.reading.as_ref() {
            if !self.busy
                && self.notice.is_empty()
                && !r.book.comic()
                && (r.layout.columns != layout.columns || r.layout.rows != layout.rows)
            {
                self.load(r.book.id.clone(), None, w, cx);
            }
        }
        let main = if let Some(r) = &self.reading {
            self.reading_view(r, p, cx)
        } else {
            self.shelf(p, cx)
        };
        let msg: String = if self.busy {
            "正在读取…".to_string()
        } else if self.notice.is_empty() {
            if self.reading.is_some() {
                "← →  翻页      B  书签      Esc  返回".into()
            } else {
                "拖放导入     ·     ⌘ / Ctrl + O  选择文件".into()
            }
        } else {
            self.notice.clone()
        };
        let msg = if self.sync.status.is_empty() {
            msg
        } else {
            format!("{}       {}", self.sync.status, msg)
        };
        div()
            .id("reader")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(rgb(p.ink))
            .bg(rgb(p.paper))
            .on_drop(
                cx.listener(|s, paths: &ExternalPaths, _, cx| {
                    s.library(paths.paths().to_vec(), cx)
                }),
            )
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                let key = event.keystroke.key.as_str();
                let cmd = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                let action = match key {
                    "q" if cmd => {
                        cx.quit();
                        return;
                    }
                    "o" if cmd => Action::Pick,
                    "escape" if s.panel => Action::Panel,
                    "escape" => Action::Home,
                    "left" | "pageup" => Action::Prev,
                    "right" | "pagedown" | "space" => Action::Next,
                    "b" => Action::Mark,
                    "n" => Action::Night,
                    "t" => Action::Panel,
                    _ => return,
                };
                s.perform(action, w, cx);
            }))
            .child(div().flex_1().min_h_0().w_full().child(main))
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .h(px(30.))
                    .px_6()
                    .bg(rgb(p.tint))
                    .text_color(rgb(if self.notice.is_empty() {
                        p.muted
                    } else {
                        0xc16c50
                    }))
                    .text_xs()
                    .line_height(px(30.))
                    .truncate()
                    .child(msg),
            )
    }
}
