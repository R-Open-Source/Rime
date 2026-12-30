use super::*;
use crate::tools::Overlay;

fn card(p: Palette) -> Div {
    col()
        .occlude()
        .bg(rgb(p.window))
        .border_1()
        .border_color(rgb(p.rule))
        .rounded(px(15.))
        .shadow_lg()
}

fn section(text: &'static str, p: Palette) -> Div {
    title(text, 12., p.muted).flex_none()
}

fn option(
    name: &'static str,
    cmd: Tool,
    selected: bool,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    afford(name, Action::Tool(cmd), cx)
        .flex_1()
        .min_w_0()
        .justify_center()
        .rounded(px(7.))
        .h(px(30.))
        .when(selected, |d| d.bg(rgb(p.window)).shadow_sm())
        .when(!selected, |d| d.hover(move |s| s.bg(rgb(p.hover))))
        .child(title(name, 13., if selected { p.accent } else { p.muted }).truncate())
}

fn segments(p: Palette) -> Div {
    row()
        .p(px(3.))
        .gap(px(3.))
        .w_full()
        .flex_none()
        .rounded(px(10.))
        .bg(rgb(p.field))
}

fn step(
    name: &'static str,
    auto_margin: Option<bool>,
    value: String,
    lower: Action,
    higher: Action,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Div {
    let control = |add: bool, cmd, cx: &mut Context<Reader>| {
        afford((name, usize::from(add)), cmd, cx)
            .size(px(29.))
            .rounded(px(7.))
            .justify_center()
            .hover(move |d| d.bg(rgb(p.hover)))
            .child(glyph(if add { "add" } else { "minus" }, 16., p.ink))
    };
    row()
        .w_full()
        .flex_none()
        .justify_between()
        .child(row().gap(px(8.)).child(label(name, 14., p.ink)).when_some(
            auto_margin,
            |d, auto| {
                d.child(
                    afford("automatic-margin", Action::Tool(Tool::AutoMargin), cx)
                        .h(px(26.))
                        .px(px(7.))
                        .rounded(px(6.))
                        .when(auto, |d| d.bg(rgb(p.active)))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(label("自动", 12., p.accent)),
                )
            },
        ))
        .child(
            row()
                .p(px(2.))
                .bg(rgb(p.field))
                .rounded(px(9.))
                .child(control(false, lower, cx))
                .child(title(value, 13., p.ink).w(px(76.)).text_center())
                .child(control(true, higher, cx)),
        )
}

impl Reader {
    pub(super) fn reader_drawer(&self, r: &Reading, p: Palette, cx: &mut Context<Self>) -> Div {
        let width = if self.compact() { 248. } else { 240. };
        let active = self.tools.pane;
        let mut header = row().flex_none().w_full().px_3().py_2().gap_1();
        if r.book.comic() {
            header = header.child(title("目录与书签", 14., p.ink).flex_1());
        } else {
            for (k, name) in [
                (Pane::Contents, "目录"),
                (Pane::Notes, "笔记"),
                (Pane::Find, "搜索"),
            ] {
                header = header.child(
                    afford(name, Action::Tool(Tool::Tab(k)), cx)
                        .flex_1()
                        .h(px(30.))
                        .justify_center()
                        .rounded(px(8.))
                        .when(active == k, |d| d.bg(rgb(p.active)))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(title(
                            name,
                            13.,
                            if active == k { p.accent } else { p.muted },
                        )),
                );
            }
        }
        let mut pane = col()
            .w(px(width))
            .flex_none()
            .min_h_0()
            .h_full()
            .child(header.child(tool("close", Action::Tool(Tool::ClosePanel), false, p, cx)));
        if self.compact() {
            pane = pane.h_auto().flex_1();
        }
        match active {
            Pane::Contents => pane.child(self.outline(r, p, cx)),
            Pane::Find => {
                let t = &self.tools;
                let query = &t.query;
                let focused = self.editing_query();
                let mut field = afford("book-query", Action::Tool(Tool::FocusQuery), cx)
                    .flex_none()
                    .mx_3()
                    .px_2()
                    .h(px(35.))
                    .gap(px(6.))
                    .rounded(px(9.))
                    .bg(rgb(p.window))
                    .border_1()
                    .border_color(rgb(if focused { p.accent } else { p.rule }))
                    .child(glyph("search", 16., p.muted));
                if focused {
                    field = field.child(self.edit_line(query, 13., "搜索这本书", p, cx));
                } else {
                    field = field.child(
                        label(
                            if query.value.is_empty() {
                                "搜索这本书"
                            } else {
                                query.value.as_str()
                            }
                            .to_string(),
                            13.,
                            if query.value.is_empty() {
                                p.faint
                            } else {
                                p.ink
                            },
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    );
                }
                if !query.value.is_empty() {
                    field = field.child(
                        row()
                            .id("query-clear")
                            .cursor_pointer()
                            .on_click(cx.listener(|s, _, w, cx| {
                                cx.stop_propagation();
                                s.perform(Action::Tool(Tool::ClearQuery), w, cx);
                            }))
                            .child(glyph("close", 15., p.faint)),
                    );
                }
                let n = t.hits.len();
                let summary = if t.searching {
                    "正在查找…".into()
                } else if query.value.trim().is_empty() {
                    "输入关键词查找正文".into()
                } else if n == 0 {
                    "没有匹配的内容".into()
                } else if t.more {
                    "前 200 处匹配".into()
                } else if let Some(i) = t.current {
                    format!("第 {} / {} 处", i + 1, n)
                } else {
                    format!("找到 {n} 处")
                };
                let mut line = row()
                    .flex_none()
                    .px_4()
                    .my_1()
                    .h(px(32.))
                    .child(label(summary, 12., p.muted).flex_1());
                if n > 0 {
                    line = line
                        .child(tool(
                            "up",
                            Action::Tool(Tool::Hit(t.current.map_or(n - 1, |i| (i + n - 1) % n))),
                            false,
                            p,
                            cx,
                        ))
                        .child(tool(
                            "down",
                            Action::Tool(Tool::Hit(t.current.map_or(0, |i| (i + 1) % n))),
                            false,
                            p,
                            cx,
                        ));
                }
                pane.child(field)
                    .child(line)
                    .child(self.passage_rows(false, n, p, cx))
            }
            Pane::Notes => {
                let n = r.annotations.len();
                pane.child(
                    label(format!("划线与批注  ·  {n}"), 12., p.muted)
                        .flex_none()
                        .px_4()
                        .py_2(),
                )
                .when(n == 0, |d| {
                    d.child(
                        label("选中文字后，可以划线或写批注。", 13., p.muted)
                            .px_4()
                            .mt_4(),
                    )
                })
                .child(self.passage_rows(true, n, p, cx))
            }
        }
    }

    fn passage_rows(&self, notes: bool, n: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let list = uniform_list(
            if notes {
                "annotation-list"
            } else {
                "search-list"
            },
            n,
            cx.processor(move |s, indices: std::ops::Range<usize>, _, cx| {
                let Some(r) = &s.reading else { return vec![] };
                indices
                    .filter_map(|i| {
                        let (span, excerpt, note, cmd) = if notes {
                            let a = r.annotations.get(i)?;
                            (
                                a.entry.range,
                                a.excerpt.as_str(),
                                a.entry.note.as_str(),
                                Tool::GoNote(i),
                            )
                        } else {
                            let hit = s.tools.hits.get(i)?;
                            (hit.range, hit.excerpt.as_str(), "", Tool::Hit(i))
                        };
                        let selected = !notes && s.tools.current == Some(i);
                        let mut content = afford(("passage", i), Action::Tool(cmd), cx)
                            .min_w_0()
                            .flex_1()
                            .flex_col()
                            .items_start()
                            .justify_center()
                            .gap(px(3.))
                            .child(
                                title(r.toc.label(span.start.part).to_owned(), 12., p.accent)
                                    .w_full()
                                    .truncate(),
                            )
                            .child(label(excerpt.to_owned(), 13., p.ink).w_full().truncate());
                        if notes && !note.is_empty() {
                            content = content.child(
                                label(note.replace('\n', " "), 12., p.muted)
                                    .w_full()
                                    .truncate(),
                            );
                        }
                        Some(
                            row()
                                .h(px(if notes { 82. } else { 61. }))
                                .w_full()
                                .px_2()
                                .child(
                                    row()
                                        .w_full()
                                        .px_2()
                                        .py_1()
                                        .gap_1()
                                        .rounded(px(8.))
                                        .when(selected, |d| d.bg(rgb(p.active)))
                                        .hover(move |d| d.bg(rgb(p.hover)))
                                        .child(content)
                                        .when(notes, |d| {
                                            d.child(
                                                afford(
                                                    ("edit-passage", i),
                                                    Action::Tool(Tool::EditNote(i)),
                                                    cx,
                                                )
                                                .size(px(27.))
                                                .justify_center()
                                                .rounded_md()
                                                .hover(move |d| d.bg(rgb(p.field)))
                                                .child(glyph("edit", 15., p.muted)),
                                            )
                                        }),
                                ),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.tools.lists)
        .size_full();
        div().flex_1().min_h_0().child(list)
    }

    pub(crate) fn selection_menu_bounds(&self, at: Point<Pixels>) -> Bounds<Pixels> {
        let viewport = self.viewport;
        let width = (viewport.width - px(16.)).min(px(408.));
        let height = px(61.);
        let mut first = at.y;
        let mut last = at.y;
        let mut x = at.x;
        if let Some(flow) = &self.flow
            && let Some(selected) = flow.selected()
        {
            let scroll = flow.scroll();
            let frame = scroll.bounds();
            let top = frame.top() + scroll.offset().y;
            let begin = (-scroll.offset().y / flow.line_height).floor() as usize;
            let count = (frame.size.height / flow.line_height).ceil() as usize + 1;
            let mut rows = flow
                .rows
                .iter()
                .enumerate()
                .skip(begin)
                .take(count)
                .filter(|(_, l)| selected.in_line(l).is_some())
                .map(|(ix, _)| ix);
            if let Some(i) = rows.next() {
                let j = rows.next_back().unwrap_or(i);
                first = top + flow.line_height * i as f32;
                last = top + flow.line_height * (j + 1) as f32;
                if i != j {
                    x = frame.center().x;
                }
            }
        }
        let gap = px(9.);
        let safe_top = if self.immersive { px(8.) } else { px(58.) };
        let top = if first >= safe_top + height + gap {
            first - gap - height
        } else if last + gap + height <= viewport.height - px(8.) {
            last + gap
        } else if at.y > viewport.height * 0.5 {
            safe_top
        } else {
            viewport.height - height - px(8.)
        };
        let left = (x - width * 0.5).clamp(px(8.), (viewport.width - width - px(8.)).max(px(8.)));
        Bounds::new(point(left, top), size(width, height))
    }

    pub(super) fn text_menu(&self, at: Point<Pixels>, p: Palette, cx: &mut Context<Self>) -> Div {
        let bounds = self.selection_menu_bounds(at);
        let width = bounds.size.width;
        let left = bounds.left();
        let top = bounds.top();
        let existing = self
            .flow
            .as_ref()
            .and_then(|f| f.selected())
            .and_then(|sel| {
                self.reading
                    .as_ref()?
                    .annotations
                    .iter()
                    .find(|a| a.entry.range == sel.span())
            });
        let mut menu = row()
            .absolute()
            .occlude()
            .w(width)
            .left(left)
            .top(top)
            .bg(rgb(p.window))
            .border_1()
            .border_color(rgb(p.rule))
            .shadow_lg()
            .rounded(px(14.))
            .p(px(5.))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if let Some(f) = &mut s.flow {
                    f.copy_menu = None;
                }
                cx.notify();
            }));
        let lined = existing.is_some_and(|a| a.entry.underline);
        let note = existing.is_some_and(|a| !a.entry.note.is_empty());
        for (key, name, action, active) in [
            ("copy", "复制", Action::CopyText, false),
            (
                "underline",
                if lined { "去线" } else { "划线" },
                Action::Tool(Tool::Underline),
                lined,
            ),
            ("lookup", "查询", Action::Tool(Tool::Lookup), false),
            (
                "translate",
                "翻译",
                Action::Tool(Tool::Text(Intent::Translate)),
                false,
            ),
            (
                "note",
                if note { "编辑" } else { "批注" },
                Action::Tool(Tool::Text(Intent::Note)),
                note,
            ),
            (
                "share",
                "分享",
                Action::Tool(Tool::Text(Intent::Share)),
                false,
            ),
            ("lines", "全选", Action::SelectChapter, false),
        ] {
            let color = if active { p.accent } else { p.ink };
            menu = menu.child(
                afford(key, action, cx)
                    .flex_1()
                    .flex_col()
                    .justify_center()
                    .gap(px(3.))
                    .h(px(49.))
                    .rounded(px(9.))
                    .when(active, |d| d.bg(rgb(p.soft)))
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(glyph(key, 17., color))
                    .child(label(name, 12., color)),
            );
        }
        menu
    }

    fn typography(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let a = self.appearance;
        let margin = a.margin_for(self.available_width());
        let small = self.viewport.width < px(520.);
        let inset = if small { px(9.) } else { px(22.) };
        let width = (self.viewport.width - inset * 2.).min(px(348.));
        let trigger = self.tools.format_bounds.get();
        let right = (self.viewport.width - trigger.center().x - width * 0.5)
            .clamp(inset, (self.viewport.width - width - inset).max(inset));
        let height = self.viewport.height - px(FOOTER_HEIGHT + READER_HEADER_HEIGHT);
        let comic = self.reading.as_ref().is_some_and(|r| r.book.comic());
        let mut inner = col()
            .id("type-options")
            .min_h_0()
            .max_h(height)
            .overflow_y_scroll()
            .p_4()
            .gap(px(12.));
        inner = inner.child(
            row()
                .w_full()
                .flex_none()
                .child(
                    title(
                        if comic {
                            "漫画阅读"
                        } else {
                            "阅读排版"
                        },
                        16.,
                        p.ink,
                    )
                    .flex_1(),
                )
                .when(!comic, |d| {
                    d.child(
                        afford("reset-type", Action::Tool(Tool::Reset), cx)
                            .p_1()
                            .child(label("重置", 12., p.accent)),
                    )
                })
                .child(tool("close", Action::Tool(Tool::Close), false, p, cx)),
        );
        if comic {
            inner = inner
                .child(section("画面大小", p))
                .child(
                    segments(p)
                        .child(option(
                            "适合页面",
                            Tool::ComicFit(false),
                            !a.fit_width,
                            p,
                            cx,
                        ))
                        .child(option("适合宽度", Tool::ComicFit(true), a.fit_width, p, cx)),
                )
                .child(section("翻页方向", p))
                .child(
                    segments(p)
                        .child(option("从左到右", Tool::ComicRtl(false), !a.rtl, p, cx))
                        .child(option("从右到左", Tool::ComicRtl(true), a.rtl, p, cx)),
                );
        } else {
            inner = inner
                .child(
                    segments(p)
                        .child(option(
                            "宋体",
                            Tool::Face(Face::Serif),
                            a.face == Face::Serif,
                            p,
                            cx,
                        ))
                        .child(option(
                            "黑体",
                            Tool::Face(Face::Sans),
                            a.face == Face::Sans,
                            p,
                            cx,
                        ))
                        .child(option(
                            "楷体",
                            Tool::Face(Face::Kai),
                            a.face == Face::Kai,
                            p,
                            cx,
                        )),
                )
                .child(step(
                    "字号",
                    None,
                    format!("{}", a.font),
                    Action::Size(-1),
                    Action::Size(1),
                    p,
                    cx,
                ))
                .child(step(
                    "左右留白",
                    Some(a.margin.is_none()),
                    format!("{margin:.0} px"),
                    Action::Tool(Tool::Margin(-8)),
                    Action::Tool(Tool::Margin(8)),
                    p,
                    cx,
                ))
                .child(step(
                    "行距",
                    None,
                    format!("{:.2} 倍", a.spacing),
                    Action::Tool(Tool::Spacing(-0.1)),
                    Action::Tool(Tool::Spacing(0.1)),
                    p,
                    cx,
                ))
                .child(div().h(px(1.)).w_full().flex_none().bg(rgb(p.rule)));
            for (name, cmd, enabled) in [
                ("首行缩进两字", Tool::Indent, a.indent),
                ("段落间空一行", Tool::Gap, a.paragraph_gap),
            ] {
                inner = inner.child(
                    afford(name, Action::Tool(cmd), cx)
                        .flex_none()
                        .w_full()
                        .justify_between()
                        .h(px(27.))
                        .child(label(name, 14., p.ink))
                        .child(
                            row()
                                .w(px(34.))
                                .h(px(21.))
                                .p(px(3.))
                                .rounded_full()
                                .bg(rgb(if enabled { p.accent } else { p.hover }))
                                .when(enabled, |d| d.justify_end())
                                .child(div().rounded_full().size(px(15.)).bg(rgb(if enabled {
                                    p.window
                                } else {
                                    p.muted
                                }))),
                        ),
                );
            }
            inner = inner
                .child(section("翻页方式", p))
                .child(
                    segments(p)
                        .child(option(
                            "连续滚动",
                            Tool::Page(Turn::Scroll),
                            a.turn == Turn::Scroll,
                            p,
                            cx,
                        ))
                        .child(option(
                            "上下翻页",
                            Tool::Page(Turn::Vertical),
                            a.turn == Turn::Vertical,
                            p,
                            cx,
                        ))
                        .child(option(
                            "左右翻页",
                            Tool::Page(Turn::Horizontal),
                            a.turn == Turn::Horizontal,
                            p,
                            cx,
                        )),
                )
                .when(a.turn != Turn::Scroll, |d| {
                    d.child(label("滚轮、方向键或点击两侧留白翻页", 12., p.faint).flex_none())
                });
        }
        card(p)
            .absolute()
            .right(right)
            .bottom(px(FOOTER_HEIGHT + 6.))
            .w(width)
            .max_h(height + px(2.))
            .child(inner)
    }

    pub(super) fn reader_overlay(
        &self,
        layer: &Overlay,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let modal = matches!(
            layer,
            Overlay::Note { .. } | Overlay::Share(_) | Overlay::Translate(_)
        );
        let root = div()
            .id("reading-tools")
            .absolute()
            .inset_0()
            .occlude()
            .when(modal, |d| {
                d.bg(rgba(0x0913276a))
                    .flex()
                    .items_center()
                    .justify_center()
            })
            .when(!self.editing_note(), |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.perform(Action::Tool(Tool::Close), w, cx);
                    }),
                )
            });
        let width = (self.viewport.width - px(24.)).min(px(444.));
        match layer {
            Overlay::Format => root.child(self.typography(p, cx)),
            Overlay::Lookup(at) => {
                let mut menu = card(p)
                    .absolute()
                    .w(px(188.))
                    .p(px(6.))
                    .left((at.x - px(94.)).clamp(px(8.), self.viewport.width - px(196.)))
                    .top((at.y + px(12.)).clamp(px(12.), self.viewport.height - px(110.)));
                for (ico, name, intent) in [
                    ("search", "在本书中查找", Intent::Search),
                    ("book", "系统词典", Intent::Dictionary),
                ] {
                    if matches!(intent, Intent::Dictionary) && !cfg!(target_os = "macos") {
                        continue;
                    }
                    menu = menu.child(
                        afford(name, Action::Tool(Tool::Text(intent)), cx)
                            .h(px(37.))
                            .px_2()
                            .gap_2()
                            .rounded(px(8.))
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .child(glyph(ico, 16., p.muted))
                            .child(label(name, 13., p.ink)),
                    );
                }
                root.child(menu)
            }
            Overlay::Note {
                range,
                original,
                quote,
                underlined,
            } => {
                let chapter = self
                    .reading
                    .as_ref()
                    .unwrap()
                    .toc
                    .label(range.start.part)
                    .to_owned();
                let existing = original.is_some();
                let disabled = self.tools.draft.value.trim().is_empty() && !*underlined;
                root.child(
                    card(p)
                        .w(width)
                        .p_4()
                        .gap_3()
                        .child(
                            row()
                                .w_full()
                                .gap_2()
                                .child(glyph("note", 18., p.accent))
                                .child(title(
                                    if existing {
                                        "编辑批注"
                                    } else {
                                        "写批注"
                                    },
                                    16.,
                                    p.ink,
                                ))
                                .child(label(chapter, 12., p.muted).truncate().min_w_0().flex_1()),
                        )
                        .child(
                            label(quote.clone(), 13., p.muted)
                                .border_l_2()
                                .border_color(rgb(p.accent))
                                .pl_2()
                                .truncate(),
                        )
                        .child(self.note_input(p, cx))
                        .child(
                            row()
                                .justify_between()
                                .child(
                                    afford("also-underline", Action::Tool(Tool::ToggleLine), cx)
                                        .gap_1()
                                        .child(glyph(
                                            "underline",
                                            16.,
                                            if *underlined { p.accent } else { p.muted },
                                        ))
                                        .child(label(
                                            if *underlined {
                                                "保留划线"
                                            } else {
                                                "同时划线"
                                            },
                                            12.,
                                            if *underlined { p.accent } else { p.muted },
                                        ))
                                        .when(*underlined, |d| {
                                            d.child(glyph("check", 14., p.accent))
                                        }),
                                )
                                .child(label(
                                    format!("{} / 4096 B", self.tools.draft.value.len()),
                                    11.,
                                    p.faint,
                                )),
                        )
                        .child(
                            row()
                                .gap_2()
                                .when(existing, |d| {
                                    d.child(
                                        afford("delete-note", Action::Tool(Tool::DeleteNote), cx)
                                            .p_1()
                                            .gap_1()
                                            .child(glyph("trash", 15., p.muted))
                                            .child(label("移除", 13., p.muted)),
                                    )
                                })
                                .child(div().flex_1())
                                .child(btn("取消", "", Action::Tool(Tool::Close), false, p, cx))
                                .child(
                                    btn("保存", "", Action::Tool(Tool::SaveNote), true, p, cx)
                                        .when(disabled, |d| d.opacity(0.42)),
                                ),
                        ),
                )
            }
            Overlay::Share(text) | Overlay::Translate(text) => {
                let translate = matches!(layer, Overlay::Translate(_));
                root.child(
                    card(p)
                        .w(width)
                        .p_4()
                        .gap_3()
                        .child(title(
                            if translate {
                                "翻译选中文字"
                            } else {
                                "分享摘录"
                            },
                            16.,
                            p.ink,
                        ))
                        .child(label(text.replace('\n', " "), 14., p.muted).truncate())
                        .when(translate, |d| {
                            d.child(label(
                                if text.len() > 1500 {
                                    "选区过长，请先复制或缩短选区。"
                                } else {
                                    "网页翻译会将所选文字发送给 Google 翻译。"
                                },
                                13.,
                                p.muted,
                            ))
                        })
                        .child(
                            row()
                                .justify_end()
                                .gap_1()
                                .child(btn("取消", "", Action::Tool(Tool::Close), false, p, cx))
                                .child(btn(
                                    "复制",
                                    "",
                                    Action::Tool(Tool::CopyExcerpt),
                                    false,
                                    p,
                                    cx,
                                ))
                                .when(!translate || text.len() <= 1500, |d| {
                                    d.child(btn(
                                        if translate {
                                            "网页翻译"
                                        } else {
                                            "存为文本"
                                        },
                                        "",
                                        Action::Tool(if translate {
                                            Tool::OpenTranslate
                                        } else {
                                            Tool::Export
                                        }),
                                        true,
                                        p,
                                        cx,
                                    ))
                                }),
                        ),
                )
            }
        }
    }
}
