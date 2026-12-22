use super::*;

impl Reader {
    pub(super) fn reader_ui(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let comic = r.book.comic();
        let marked = r.marks.iter().any(|m| m.position == r.page.position);
        let mut actions = row().flex_none().gap(px(5.));
        if comic {
            actions = actions
                .child(btn(
                    if self.appearance.fit_width {
                        "适页"
                    } else {
                        "适宽"
                    },
                    "expand",
                    Action::Fit,
                    false,
                    p,
                    cx,
                ))
                .child(btn(
                    if self.appearance.rtl {
                        "右翻"
                    } else {
                        "左翻"
                    },
                    "swap",
                    Action::Flip,
                    self.appearance.rtl,
                    p,
                    cx,
                ));
        } else {
            actions = actions
                .child(
                    row()
                        .gap(px(3.))
                        .rounded(px(10.))
                        .bg(rgb(p.field))
                        .px(px(2.))
                        .child(btn("A−", "", Action::Size(-2), false, p, cx))
                        .child(label(self.appearance.font.to_string(), 12., p.faint))
                        .child(btn("A＋", "", Action::Size(2), false, p, cx)),
                )
                .child(tool("lines", Action::Spacing, false, p, cx));
        }
        actions = actions
            .child(theme(self.appearance.night, p, cx))
            .child(tool(
                if marked { "marked" } else { "bookmark" },
                Action::Mark,
                marked,
                p,
                cx,
            ));
        let mut view = col()
            .size_full()
            .relative()
            .bg(rgb(p.paper))
            .when(self.panel, |v| {
                v.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(240.))
                        .child(side_surface(p, p.paper)),
                )
            })
            .child(
                row()
                    .w_full()
                    .h(px(60.))
                    .flex_none()
                    .pl(px(MAC + 16.))
                    .pr(px(21.))
                    .gap_2()
                    .child(tool("back", Action::Home, false, p, cx))
                    .child(tool("panel", Action::Panel, self.panel, p, cx))
                    .child(div().h(px(16.)).w(px(1.)).bg(rgb(p.rule)).mx_1())
                    .child(
                        title(r.book.title.clone(), 14., p.ink)
                            .truncate()
                            .max_w(relative(0.36)),
                    )
                    .child(gap())
                    .child(actions),
            );
        if let Some(other) = r.book.conflict {
            let msg = if comic {
                format!("其他设备停在第 {} 页", other.part + 1)
            } else {
                format!(
                    "其他设备停在第 {} 节，第 {} 个字符附近",
                    other.part + 1,
                    other.offset + 1
                )
            };
            view = view.child(
                sheet(p)
                    .mx_6()
                    .child(label(msg, 13., p.ink).flex_1())
                    .child(btn("保留本机", "", Action::Resolve(true), false, p, cx))
                    .child(btn("使用远端", "", Action::Resolve(false), true, p, cx)),
            );
        }
        let mut middle = row().flex_1().min_h_0().items_stretch();
        if self.panel {
            let mut side = div()
                .id("toc")
                .w(px(240.))
                .flex_none()
                .h_full()
                .overflow_y_scroll()
                .px(px(16.))
                .py_5()
                .child(title("书签", 12., p.faint).ml_2().mb_2());
            if r.marks.is_empty() {
                side = side.child(label("暂无书签", 13., p.muted).pl_2());
            }
            for (i, m) in r.marks.iter().enumerate() {
                let at = m.position;
                side = side.child(
                    afford(("mark", i), Action::Jump(at), cx)
                        .w_full()
                        .p_2()
                        .gap_2()
                        .rounded_md()
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(glyph("marked", 15., p.accent))
                        .child(label(m.label.replace('\n', " "), 13., p.ink).truncate()),
                );
            }
            side = side.child(title("目录", 12., p.faint).mt_6().ml_2().mb_2());
            for &(part, ref text) in &r.toc {
                let active = part == r.page.position.part;
                let name = if comic {
                    format!("第 {} 页", part + 1)
                } else if text == "正文" {
                    format!("正文 · {}", part + 1)
                } else {
                    text.clone()
                };
                side = side.child(
                    afford(
                        ("part", part as usize),
                        Action::Jump(Location { part, offset: 0 }),
                        cx,
                    )
                    .w_full()
                    .gap_2()
                    .px_2()
                    .py(px(10.))
                    .rounded(px(8.))
                    .when(active, |d| d.bg(rgb(p.active)))
                    .when(!active, |d| d.hover(move |d| d.bg(rgb(p.hover))))
                    .child(label(name, 14., if active { p.accent } else { p.ink }).truncate()),
                );
            }
            middle = middle.child(side)
        }
        let mut pages = col().min_w_0().flex_1().items_center();
        let mut canvas = col()
            .w_full()
            .flex_1()
            .min_h_0()
            .items_center()
            .px(px(42.))
            .pt(px(16.));
        if let Some(image) = r.image.as_ref() {
            canvas = if self.appearance.fit_width {
                let size = image.size(0);
                let ratio = (size.height.0 as f32) / (size.width.0.max(1) as f32);
                canvas.child(
                    div()
                        .id(("strip", r.page.position.part as usize))
                        .size_full()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .w_full()
                                .aspect_ratio(1. / ratio)
                                .child(img(image.clone()).size_full()),
                        ),
                )
            } else {
                canvas.child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            };
        } else {
            let name = r.page.label.as_str();
            let head = r.page.position.offset == 0
                && r.page.text.lines().next().is_some_and(|s| s.trim() == name);
            let text = if head {
                r.page
                    .text
                    .split_once('\n')
                    .map(|(_, body)| body)
                    .unwrap_or("")
            } else {
                &r.page.text
            };
            let mut body = div()
                .id((
                    "body",
                    ((r.page.position.part as usize) << 24) + r.page.position.offset as usize,
                ))
                .w_full()
                .max_w(px(762.))
                .flex_1()
                .overflow_y_scroll()
                .when(cfg!(target_os = "macos"), |d| d.font_family("Songti SC"));
            let heading = if head {
                title(name.to_string(), self.appearance.font as f32 + 5., p.ink)
                    .mb(px(16.))
                    .mt_2()
            } else {
                label(name.to_string(), 13., p.muted).mb_4()
            };
            body = body.child(heading).child(
                div()
                    .text_size(px(self.appearance.font as f32))
                    .line_height(px(self.appearance.font as f32 * self.appearance.spacing))
                    .child(text.to_owned()),
            );
            canvas = canvas.child(body);
        }
        pages = pages.child(canvas);
        let reversed = comic && self.appearance.rtl;
        let left = if reversed { r.page.next } else { r.page.prev };
        let right = if reversed { r.page.prev } else { r.page.next };
        let mut pager = row()
            .items_center()
            .gap(px(16.))
            .w_full()
            .max_w(px(762.))
            .py(px(12.))
            .flex_none();
        let info = if comic {
            format!("{} / {} 页", r.page.position.part + 1, r.book.parts)
        } else {
            format!("第 {} 节", r.page.position.part + 1)
        };
        let go = |key: &'static str, at: Option<Location>, cx: &mut Context<Self>| {
            if let Some(at) = at {
                tool(key, Action::Jump(at), false, p, cx).into_any_element()
            } else {
                row()
                    .size(px(32.))
                    .justify_center()
                    .opacity(0.38)
                    .child(glyph(key, 18., p.muted))
                    .into_any_element()
            }
        };
        pager = pager
            .child(go("left", left, cx))
            .child(label(info, 12., p.muted).flex_none())
            .child(
                div()
                    .flex_1()
                    .h(px(3.))
                    .rounded_full()
                    .bg(rgb(p.rule))
                    .child(
                        div()
                            .w(relative(r.page.fraction))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(p.accent)),
                    ),
            )
            .child(title(format!("{:.0}%", r.page.fraction * 100.), 12., p.muted).flex_none())
            .child(go("right", right, cx));
        pages = pages.child(row().justify_center().w_full().px_8().child(pager));
        view.child(middle.child(pages))
    }
}
