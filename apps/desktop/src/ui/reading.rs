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
                    "其他设备停在{}，第 {} 个字符附近",
                    r.toc.label(other.part),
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
            middle = middle.child(self.outline(r, p, cx));
        }
        let mut pages = col().min_w_0().flex_1().items_center();
        let mut canvas = col()
            .w_full()
            .flex_1()
            .min_h_0()
            .items_center()
            .when(comic, |v| v.px(px(42.)))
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
                        .track_scroll(&self.comic_strip)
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
        } else if let Some(flow) = &self.flow {
            let lines = flow.rows.clone();
            let size = self.appearance.font as f32;
            let (width, height) = (flow.width, flow.line_height);
            let family = flow.font.clone();
            canvas = canvas.child(
                uniform_list("reading-lines", flow.row_count(), move |visible, _, _| {
                    visible
                        .map(|i| {
                            let Some(line) = lines.get(i) else {
                                return row().w_full().h(height);
                            };
                            row().w_full().h(height).justify_center().child(
                                div()
                                    .w(width)
                                    .font(family.clone())
                                    .text_color(rgb(p.ink))
                                    .whitespace_nowrap()
                                    .text_size(px(size + if line.heading { 5. } else { 0. }))
                                    .when(line.heading, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .line_height(height)
                                    .child(line.text.clone()),
                            )
                        })
                        .collect()
                })
                .size_full()
                .track_scroll(&flow.handle),
            );
        }
        pages = pages.child(canvas.when(comic, |d| {
            d.on_scroll(cx.listener(|s, e, w, cx| {
                s.wheel_comic(e, w, cx);
            }))
        }));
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
            r.toc.caption(r.page.position.part)
        };
        let go = |key: &'static str, at: Option<Location>, cx: &mut Context<Self>| {
            let action = if let Some(flow) = &self.flow {
                let forward = key == "right";
                flow.can_move(forward)
                    .then_some(if forward { Action::Next } else { Action::Prev })
            } else {
                at.map(Action::Jump)
            };
            if let Some(action) = action {
                tool(key, action, false, p, cx).into_any_element()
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
            .child(
                label(info, 12., p.muted)
                    .max_w(relative(0.36))
                    .truncate()
                    .flex_none(),
            )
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
impl Reader {
    fn chapter_start(&self, r: &Reading) -> usize {
        // Bookmark header, at least one bookmark/empty row and the contents header.
        2 + r.marks.len().max(1) + usize::from(r.toc.front > 0)
    }

    pub(in crate::ui) fn outline(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let start = self.chapter_start(r);
        let hidden = if self.front_open { 0 } else { r.toc.front };
        let count = start + r.toc.items.len() - hidden;
        let rows = uniform_list(
            "contents-list",
            count,
            cx.processor(move |reader, items: std::ops::Range<usize>, _, cx| {
                let Some(r) = reader.reading.as_ref() else {
                    return vec![];
                };
                let mut rows = Vec::with_capacity(items.len());
                for ix in items {
                    let mut cell = row().h(px(40.)).w_full().px_4();
                    if ix == 0 {
                        cell = cell.child(title("书签", 12., p.faint).ml_2());
                    } else if ix == 1 && r.marks.is_empty() {
                        cell = cell.child(label("暂无书签", 13., p.muted).ml_2());
                    } else if ix <= r.marks.len() {
                        let m = &r.marks[ix - 1];
                        cell = cell.child(
                            afford(("mark", ix), Action::Jump(m.position), cx)
                                .w_full()
                                .h(px(36.))
                                .rounded_md()
                                .px_2()
                                .gap_2()
                                .hover(move |d| d.bg(rgb(p.hover)))
                                .child(glyph("marked", 15., p.accent))
                                .child(label(m.label.replace('\n', " "), 13., p.ink).truncate()),
                        );
                    } else if ix == start - 1 - usize::from(r.toc.front > 0) {
                        cell = cell
                            .child(title("目录", 12., p.faint).ml_2())
                            .child(div().flex_1());
                        if !r.book.comic() {
                            cell = cell.child(
                                label(
                                    format!("{} 章", r.toc.items.len() - r.toc.front),
                                    11.,
                                    p.faint,
                                )
                                .mr_2(),
                            );
                        }
                    } else if ix < start {
                        cell = cell.child(
                            afford("front", Action::Front, cx)
                                .w_full()
                                .h(px(36.))
                                .rounded_md()
                                .px_2()
                                .gap_2()
                                .hover(move |d| d.bg(rgb(p.hover)))
                                .child(glyph(
                                    if reader.front_open { "down" } else { "right" },
                                    14.,
                                    p.muted,
                                ))
                                .child(label("卷首", 13., p.muted)),
                        );
                    } else {
                        let index = ix - start + hidden;
                        let (part, _) = &r.toc.items[index];
                        let active = index == r.toc.index(r.page.position.part);
                        let name = if r.book.comic() {
                            format!("第 {} 页", part + 1)
                        } else {
                            r.toc.name(index).to_owned()
                        };
                        cell = cell.child(
                            afford(
                                ("part", *part as usize),
                                Action::Jump(Location {
                                    part: *part,
                                    offset: 0,
                                }),
                                cx,
                            )
                            .w_full()
                            .h(px(37.))
                            .rounded(px(8.))
                            .px_2()
                            .when(index < r.toc.front, |d| d.pl(px(30.)))
                            .when(active, |d| d.bg(rgb(p.active)))
                            .when(!active, |d| d.hover(move |d| d.bg(rgb(p.hover))))
                            .child(
                                label(name, 14., if active { p.accent } else { p.ink }).truncate(),
                            ),
                        );
                    }
                    rows.push(cell);
                }
                rows
            }),
        )
        .size_full()
        .track_scroll(&self.toc_scroll);
        div()
            .w(px(240.))
            .flex_none()
            .h_full()
            .min_h_0()
            .py_2()
            .child(rows)
    }

    pub(crate) fn reveal_chapter(&self, r: &Reading) {
        let hidden = if self.front_open { 0 } else { r.toc.front };
        let i = r.toc.index(r.page.position.part);
        self.toc_scroll.scroll_to_item(
            self.chapter_start(r) + i.saturating_sub(hidden),
            ScrollStrategy::Nearest,
        );
    }

    fn wheel_comic(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || e.modifiers.control || e.modifiers.platform {
            return;
        }
        let dy = f32::from(e.delta.pixel_delta(px(36.)).y);
        if dy == 0. {
            return;
        }
        if self.appearance.fit_width {
            let y = -self.comic_strip.offset().y;
            let remaining = self.comic_strip.max_offset().y - y;
            if (dy < 0. && remaining > px(1.)) || (dy > 0. && y > px(1.)) {
                self.comic_wheel = 0.;
                return;
            }
        }
        if self
            .last_wheel_turn
            .is_some_and(|t| t.elapsed().as_millis() < 300)
        {
            return;
        }
        if self.comic_wheel.signum() != dy.signum() {
            self.comic_wheel = 0.;
        }
        self.comic_wheel += dy;
        if self.comic_wheel.abs() >= 64. || matches!(e.delta, ScrollDelta::Lines(_)) {
            self.last_wheel_turn = Some(std::time::Instant::now());
            self.comic_wheel = 0.;
            self.perform(if dy < 0. { Action::Next } else { Action::Prev }, w, cx);
        }
    }
}
