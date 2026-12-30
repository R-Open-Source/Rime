use super::*;
use crate::tools::Overlay;

struct ReaderTip(&'static str, Palette);
impl Render for ReaderTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        label(self.0, 12., self.1.window)
            .bg(rgb(self.1.ink))
            .rounded_md()
            .px_3()
            .py_2()
            .shadow_sm()
    }
}

fn reader_inset(width: f32) -> f32 {
    (appearance::Appearance::auto_margin(width) - 16.).max(10.)
}

impl Reader {
    fn reading_toolbar(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let marked = r.marks.iter().any(|m| m.position == r.page.position);
        let tiny = self.viewport.width < px(480.);
        let inset = reader_inset(f32::from(self.viewport.width));
        titlebar()
            .w_full()
            .h(px(READER_HEADER_HEIGHT))
            .flex_none()
            .pl(px(if cfg!(target_os = "macos") {
                MAC + if tiny { 4. } else { 16. }
            } else {
                inset
            }))
            .pr(px(inset))
            .gap(px(if tiny { 4. } else { 10. }))
            .border_b_1()
            .border_color(rgba((p.ink << 8) | 0x18))
            .child(
                tool("left", Action::Home, false, p, cx)
                    .tooltip(move |_, cx| cx.new(|_| ReaderTip("返回书架", p)).into()),
            )
            .child(
                label(r.book.title.clone(), if tiny { 14. } else { 15. }, p.ink)
                    .font_weight(FontWeight::MEDIUM)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            )
            .child(
                tool(
                    if marked { "marked" } else { "bookmark" },
                    Action::Mark,
                    marked,
                    p,
                    cx,
                )
                .tooltip(move |_, cx| {
                    cx.new(|_| {
                        ReaderTip(
                            if marked {
                                "移除书签   B"
                            } else {
                                "添加书签   B"
                            },
                            p,
                        )
                    })
                    .into()
                }),
            )
            .child(
                tool("focus", Action::FocusMode, false, p, cx).tooltip(move |_, cx| {
                    cx.new(|_| ReaderTip("专注阅读   Tab 切换 · Esc 退出", p))
                        .into()
                }),
            )
    }

    fn progress_at(&self, x: Pixels) -> f32 {
        let bounds = self.tools.progress_bounds.get();
        ((x - bounds.left()) / bounds.size.width.max(px(1.))).clamp(0., 1.)
    }

    pub(super) fn reader_move(
        &mut self,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tools.scrub.is_some() {
            self.tools.scrub = e.dragging().then(|| self.progress_at(e.position.x));
            cx.notify();
        } else {
            self.text_move(e, w, cx);
        }
    }

    pub(super) fn reader_up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.tools.scrub.take().is_some() {
            let fraction = self.progress_at(e.position.x);
            self.perform(Action::Tool(Tool::Seek(fraction)), w, cx);
            cx.notify();
        } else {
            self.text_up(e, w, cx);
        }
    }

    fn reading_footer(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let comic = r.book.comic();
        let fraction = self.tools.scrub.unwrap_or(r.page.fraction).clamp(0., 1.);
        let part = self
            .tools
            .scrub
            .map_or(r.page.position.part, |f| r.seek_part(f));
        let index = r.toc.index(part);
        let total = r.toc.items.len();
        let width = self.available_width();
        let compact = width < 560.;
        let dragging = self.tools.scrub.is_some();
        let visible = |pane| self.panel_visible() && self.tools.pane == pane;
        let toggle = |pane| {
            Action::Tool(if visible(pane) {
                Tool::ClosePanel
            } else {
                Tool::Tab(pane)
            })
        };
        let title_text = if comic {
            format!("第 {} / {} 页", index + 1, total)
        } else if compact {
            r.toc.caption(part)
        } else {
            r.toc.name(index).to_owned()
        };
        // Put chapter and progress together so neither can displace a toolbar item.
        let tint = if dragging { p.accent } else { p.muted };
        let caption = row()
            .w_full()
            .h(px(18.))
            .flex_none()
            .justify_center()
            .child(
                afford("chapter-caption", Action::Panel, cx)
                    .max_w(relative(0.84))
                    .min_w_0()
                    .h_full()
                    .gap(px(7.))
                    .rounded(px(5.))
                    .px(px(6.))
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .tooltip(move |_, cx| cx.new(|_| ReaderTip("目录与书签   T", p)).into())
                    .child(label(title_text, 11., tint).min_w_0().truncate())
                    .child(label("·", 11., p.faint).flex_none())
                    .child(label(format!("{:.0}%", 100. * fraction), 11., tint).flex_none()),
            );
        let prev_next = |forward: bool, cx: &mut Context<Self>| {
            let forward_action = forward ^ (comic && self.appearance.rtl);
            let allowed = if forward_action {
                index + 1 < total
            } else {
                index > 0
            };
            let key = if forward {
                "next-chapter"
            } else {
                "prev-chapter"
            };
            if allowed {
                tool(
                    key,
                    Action::Tool(Tool::Chapter(if forward_action { 1 } else { -1 })),
                    false,
                    p,
                    cx,
                )
                .into_any_element()
            } else {
                row()
                    .size(px(32.))
                    .flex_none()
                    .justify_center()
                    .opacity(0.32)
                    .child(glyph(key, 17., p.muted))
                    .into_any_element()
            }
        };
        let bounds = self.tools.progress_bounds.clone();
        // A continuous hit area above the buttons, even at minimum window width.
        // Scrubbing previews the destination without loading or saving interim pages.
        let track = row()
            .id("book-progress")
            .h(px(30.))
            .min_w_0()
            .flex_1()
            .relative()
            .cursor_pointer()
            .child(
                canvas(|_, _, _| (), move |b, _, _, _| bounds.set(b))
                    .absolute()
                    .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if !s.busy {
                        s.tools.scrub = Some(s.progress_at(e.position.x));
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgb(p.rule))
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(rgb(p.accent)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(fraction))
                            .top(px(if dragging { -5. } else { -3.5 }))
                            .ml(px(if dragging { -7. } else { -5.5 }))
                            .size(px(if dragging { 14. } else { 11. }))
                            .rounded_full()
                            .bg(rgb(p.accent)),
                    ),
            );
        let navigation = row()
            .id("chapter-navigation")
            .w_full()
            .flex_none()
            .h(px(30.))
            .gap(px(if compact { 7. } else { 12. }))
            .child(prev_next(false, cx))
            .child(track)
            .child(prev_next(true, cx));
        let control = |key: &'static str,
                       name: &'static str,
                       action: Action,
                       selected: bool,
                       cx: &mut Context<Self>| {
            let color = if selected { p.accent } else { p.ink };
            afford(key, action, cx)
                .w(px(if compact { 40. } else { 76. }))
                .h(px(34.))
                .justify_center()
                .flex_none()
                .rounded(px(8.))
                .px(px(8.))
                .gap(px(7.))
                .when(selected, |d| d.bg(rgb(p.active)))
                .hover(move |d| d.bg(rgb(p.hover)))
                .tooltip(move |_, cx| cx.new(|_| ReaderTip(name, p)).into())
                .when(key == "type", |d| {
                    d.child(
                        label("Aa", 18., color)
                            .font_weight(FontWeight::MEDIUM)
                            .w(px(23.))
                            .text_center(),
                    )
                })
                .when(key != "type", |d| d.child(glyph(key, 20., color)))
                .when(!compact, |d| d.child(label(name, 13., color)))
        };
        let night = self.appearance.night;
        let open = matches!(self.tools.overlay, Some(Overlay::Format));
        let anchor = self.tools.format_bounds.clone();
        let format = control(
            if comic { "expand" } else { "type" },
            if comic { "画面" } else { "排版" },
            Action::Tool(Tool::Format),
            open,
            cx,
        )
        .relative()
        .child(
            canvas(|_, _, _| (), move |bounds, _, _, _| anchor.set(bounds))
                .absolute()
                .inset_0(),
        );
        let theme = control(
            if night { "sun" } else { "moon" },
            if night { "日间" } else { "夜间" },
            Action::Night,
            false,
            cx,
        );
        let controls = row()
            .id("reader-controls")
            .w_full()
            .flex_none()
            .justify_between()
            .h(px(34.))
            .child(control(
                "contents",
                "目录",
                Action::Panel,
                visible(Pane::Contents),
                cx,
            ))
            .when(!comic, |d| {
                d.child(control(
                    "note",
                    "笔记",
                    toggle(Pane::Notes),
                    visible(Pane::Notes),
                    cx,
                ))
            })
            .child(theme)
            .child(format)
            .when(!comic, |d| {
                d.child(control(
                    "search",
                    "搜索",
                    toggle(Pane::Find),
                    visible(Pane::Find),
                    cx,
                ))
            });
        col()
            .w_full()
            .h(px(FOOTER_HEIGHT))
            .border_t_1()
            .border_color(rgba((p.ink << 8) | 0x18))
            .flex_none()
            .px(px(reader_inset(width)))
            .pt(px(3.))
            .child(caption)
            .child(navigation)
            .child(controls)
    }

    pub(super) fn reader_ui(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let comic = r.book.comic();
        let bars = self.motion.bars();
        let side = self.motion.panel();
        let compact = self.compact();
        let mut view = col()
            .size_full()
            .relative()
            .bg(rgb(p.paper))
            .overflow_hidden();
        if side > 0. && !compact {
            view = view.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(240. * side))
                    .child(side_surface(p, p.paper)),
            );
        }
        if bars > 0. {
            view = view.child(
                col()
                    .flex_none()
                    .h(px(READER_HEADER_HEIGHT * bars))
                    .w_full()
                    .justify_end()
                    .overflow_hidden()
                    .opacity(bars)
                    .child(self.reading_toolbar(r, p, cx)),
            );
        }
        if !self.immersive
            && let Some(other) = r.book.conflict
        {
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
                    .mx_2()
                    .px_1()
                    .gap_1()
                    .child(label(msg, 12., p.ink).flex_1().truncate().min_w_0())
                    .child(btn("保留本机", "", Action::Resolve(true), false, p, cx).px_2())
                    .child(btn("使用远端", "", Action::Resolve(false), true, p, cx).px_2()),
            );
        }
        let mut middle = row().flex_1().min_h_0().items_stretch();
        if side > 0. && !compact {
            middle = middle.child(
                row()
                    .w(px(240. * side))
                    .flex_none()
                    .h_full()
                    .justify_end()
                    .overflow_hidden()
                    .opacity(side)
                    .child(self.reader_drawer(r, p, cx)),
            );
        }
        let mut pages = col().min_w_0().flex_1().items_center().overflow_hidden();
        let mut canvas = col()
            .w_full()
            .flex_1()
            .min_h_0()
            .items_center()
            .when(comic, |v| {
                v.px(px(if compact { 6. } else { 34. } * bars))
                    .pt(px(16. * bars))
            })
            .when(!comic, |v| v.pt(px(24. - 8. * bars)));
        if let Some(image) = r.image.as_ref() {
            canvas = if self.appearance.fit_width {
                let size = image.size(0);
                canvas.child(
                    div()
                        .id(("strip", r.page.position.part as usize))
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.comic_strip)
                        .child(
                            div()
                                .w_full()
                                .aspect_ratio(
                                    size.width.0.max(1) as f32 / size.height.0.max(1) as f32,
                                )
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
            canvas = canvas
                .pb(flow.bottom_gap() + px(24. * (1. - bars)))
                .child(self.text_pages(flow, r, p, cx));
        }
        pages = pages.child(
            canvas
                .id("reading-canvas")
                .when(!comic, |d| {
                    d.on_mouse_down(MouseButton::Left, cx.listener(Self::text_down))
                        .on_mouse_down(MouseButton::Right, cx.listener(Self::text_down))
                })
                .when(comic, |d| {
                    d.on_scroll(cx.listener(|s, e, w, cx| s.wheel_comic(e, w, cx)))
                        .on_click(cx.listener(|s, _, w, cx| s.perform(Action::FocusMode, w, cx)))
                }),
        );
        if bars > 0. {
            pages = pages.child(
                col()
                    .w_full()
                    .flex_none()
                    .h(px(FOOTER_HEIGHT * bars))
                    .overflow_hidden()
                    .opacity(bars)
                    .child(self.reading_footer(r, p, cx)),
            );
        }
        view = view.child(middle.child(pages));
        if self.immersive {
            view = view.child(drag_region().h(px(if comic { 14. } else { 24. })));
        }
        if compact && side > 0. {
            view = view
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x060a1954))
                        .opacity(side)
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, w, cx| {
                                cx.stop_propagation();
                                s.perform(Action::Tool(Tool::ClosePanel), w, cx);
                            }),
                        ),
                )
                .child(
                    col()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px((side - 1.) * 248.))
                        .w(px(248.))
                        .bg(rgb(p.window))
                        .occlude()
                        .shadow_lg()
                        .child(side_surface(p, p.window))
                        .child(titlebar().h(px(46.)).flex_none())
                        .child(self.reader_drawer(r, p, cx)),
                );
        }
        view
    }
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
        div().w_full().flex_1().min_h_0().py_1().child(rows)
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
