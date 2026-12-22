use super::*;

fn art_number(b: &Book) -> usize {
    art::design(&b.title)
}
fn reading_pos(b: &Book) -> String {
    if b.conflict.is_some() {
        "两处进度待选择".into()
    } else if b.revision == 0 && !b.dirty {
        "未读".into()
    } else if b.comic() {
        format!("第 {} / {} 页", b.position.part + 1, b.parts)
    } else if b.section == "正文" {
        format!("第 {} / {} 节", b.position.part + 1, b.parts)
    } else {
        b.section.clone()
    }
}
fn meter(f: f32, c: u32, track: u32) -> Div {
    div()
        .h(px(3.))
        .w_full()
        .rounded_full()
        .bg(rgb(track))
        .child(
            div()
                .rounded_full()
                .h_full()
                .w(relative(f.clamp(0., 1.)))
                .bg(rgb(c)),
        )
}
fn progress(b: &Book) -> f32 {
    b.progress
}
fn shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(2.), rgba(0x111a3626).into()).blur_radius(px(4.)),
        BoxShadow::new(px(0.), px(8.), rgba(0x111a3620).into())
            .blur_radius(px(16.))
            .spread_radius(px(-3.)),
    ]
}
fn jacket(pic: Arc<RenderImage>, name: Option<&str>, w: f32) -> Div {
    let h = w * 1.44;
    let mut book = div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded_l(px(3.))
        .rounded_r(px(7.))
        .shadow(shadow())
        .overflow_hidden()
        .bg(rgb(0x293e54))
        .child(img(pic).size_full().object_fit(ObjectFit::Cover));
    if let Some(name) = name
        && w > 50.
    {
        let text = if name.chars().count() <= 14 {
            name.into()
        } else {
            format!("{}…", name.chars().take(13).collect::<String>())
        };
        let font = if text.chars().count() > 6 {
            w * 0.105
        } else {
            w * 0.142
        };
        book = book.child(
            div()
                .absolute()
                .top(px(h * 0.108))
                .left(px(w * 0.102))
                .right(px(w * 0.085))
                .overflow_hidden()
                .max_h(px(h * 0.235))
                .text_center()
                .child(
                    title(text, font, 0xfffae8)
                        .when(cfg!(target_os = "macos"), |d| d.font_family("Songti SC")),
                ),
        );
    }
    book.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(px((w * 0.048).max(2.)))
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgba(0x080c1933), 0.),
                linear_color_stop(rgba(0xffffff24), 1.),
            )),
    )
    .child(
        div()
            .absolute()
            .inset_0()
            .rounded_l(px(3.))
            .rounded_r(px(7.))
            .border_1()
            .border_color(rgba(0x14203618)),
    )
}
fn nav_item(
    index: u8,
    key: &'static str,
    text: &'static str,
    count: usize,
    selected: bool,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    let ink = if selected { p.accent } else { p.ink };
    afford(("nav", index as usize), Action::Filter(index), cx)
        .h(px(39.))
        .w_full()
        .rounded(px(9.))
        .px(px(12.))
        .gap(px(11.))
        .when(selected, |d| d.bg(rgb(p.active)))
        .when(!selected, |d| d.hover(move |d| d.bg(rgb(p.hover))))
        .child(glyph(key, 18., if selected { ink } else { p.muted }))
        .child(label(text, 14., ink).font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        }))
        .child(div().flex_1())
        .child(label(
            count.to_string(),
            12.,
            if selected { ink } else { p.faint },
        ))
}
impl Reader {
    pub(super) fn cover(&self, b: &Book, w: f32) -> Div {
        let actual = self.art.images.get(&b.id).cloned();
        let name = actual.is_none().then_some(b.title.as_str());
        jacket(actual.unwrap_or_else(|| art::stock(art_number(b))), name, w)
    }
    fn nav(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut nav = col()
            .h_full()
            .flex_none()
            .w(px(SIDE))
            .relative()
            .child(side_surface(p, p.window))
            .px(px(13.))
            .child(row().h(px(56.)).flex_none().child(gap()).child(tool(
                "panel",
                Action::Sidebar,
                false,
                p,
                cx,
            )))
            .child(
                title("资料库", 12., p.faint)
                    .mt(px(11.))
                    .ml(px(12.))
                    .mb(px(7.)),
            );
        for (i, (key, text)) in [
            ("shelf", "全部书籍"),
            ("book", "小说"),
            ("comic", "漫画"),
            ("bookmark", "有书签"),
            ("trash", "最近删除"),
        ]
        .iter()
        .enumerate()
        {
            let count = self.books.iter().filter(|b| in_group(i as u8, b)).count();
            nav = nav.child(nav_item(
                i as u8,
                key,
                text,
                count,
                self.filter == i as u8,
                p,
                cx,
            ));
        }
        let recent: Vec<_> = self
            .books
            .iter()
            .filter(|b| !b.trashed && (b.dirty || b.revision > 0))
            .take(3)
            .collect();
        if !recent.is_empty() {
            let mut history = div()
                .id("history")
                .flex_1()
                .mt(px(26.))
                .overflow_y_scroll()
                .child(title("最近阅读", 12., p.faint).ml(px(12.)).mb(px(10.)));
            for (i, b) in recent.into_iter().enumerate() {
                history = history.child(
                    self.book_target(afford(("recent", i), Action::Open(b.id.clone()), cx), b, cx)
                        .rounded(px(9.))
                        .p_2()
                        .gap(px(11.))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(self.cover(b, 26.))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(title(b.title.clone(), 13., p.ink).truncate())
                                .child(label(reading_pos(b), 11., p.faint).truncate()),
                        ),
                );
            }
            nav = nav.child(history);
        } else {
            nav = nav.child(div().flex_1());
        }
        let connected = self.sync.config.is_some();
        let status = if !connected {
            "连接同步服务器"
        } else if self.sync.status.starts_with("待同步") {
            "重试同步"
        } else if self.sync.status.starts_with("正在") {
            "正在同步…"
        } else if self.sync.status.starts_with("已同步") {
            "已同步"
        } else {
            "同步书库"
        };
        nav.child(
            row()
                .py(px(14.))
                .flex_none()
                .border_t_1()
                .border_color(rgb(p.rule))
                .justify_between()
                .child(
                    afford("server", Action::Sync, cx)
                        .flex_1()
                        .gap(px(9.))
                        .p_2()
                        .rounded(px(8.))
                        .hover(move |s| s.bg(rgb(p.hover)))
                        .child(glyph(
                            if connected { "sync" } else { "cloud" },
                            18.,
                            p.muted,
                        ))
                        .child(label(status, 13., p.muted)),
                )
                .when(self.sync.connected_and_idle(), |row| {
                    row.child(
                        afford("disconnect", Action::Disconnect, cx)
                            .p_2()
                            .rounded(px(8.))
                            .hover(move |s| s.bg(rgb(p.hover)))
                            .child(label("断开", 12., p.muted)),
                    )
                })
                .child(theme(self.appearance.night, p, cx)),
        )
    }
}
fn in_group(filter: u8, b: &Book) -> bool {
    if filter == 4 || b.trashed {
        return filter == 4 && b.trashed;
    }
    match filter {
        1 => !b.comic(),
        2 => b.comic(),
        3 => b.mark_count > 0,
        _ => true,
    }
}
impl Reader {
    fn toolbar(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let group = ["全部书籍", "小说", "漫画", "有书签", "最近删除"][self.filter as usize];
        let mut bar = row()
            .w_full()
            .h(px(64.))
            .flex_none()
            .px(px(30.))
            .gap(px(9.));
        if !self.appearance.sidebar {
            bar = bar
                .pl(px(MAC + 14.))
                .child(tool("panel", Action::Sidebar, false, p, cx));
        }
        let mut search = afford("find", Action::Search, cx)
            .gap(px(6.))
            .bg(rgb(p.field))
            .w(px(if width > 790. { 200. } else { 142. }))
            .h(px(33.))
            .rounded(px(9.))
            .px(px(9.))
            .border_1()
            .border_color(rgb(if self.search.editing {
                p.accent
            } else {
                p.field
            }))
            .child(glyph("search", 16., p.faint));
        let hint = self.search.value.is_empty();
        search = if self.search.editing {
            search.child(self.edit_line(&self.search, 13., "搜索书名", p, cx))
        } else {
            search.child(
                label(
                    if hint {
                        "搜索书名".to_string()
                    } else {
                        self.search.value.clone()
                    },
                    13.,
                    if hint { p.faint } else { p.ink },
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
        };
        if !hint {
            search = search.child(
                row()
                    .id("cancel-search")
                    .p_1()
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.perform(Action::Clear, w, cx)
                    }))
                    .child(glyph("close", 13., p.muted)),
            );
        }
        bar = bar.child(title(group, 20., p.ink).flex_none()).child(gap());
        if !self.appearance.sidebar && width > 810. {
            bar = bar.child(theme(self.appearance.night, p, cx)).child(tool(
                "sync",
                Action::Sync,
                false,
                p,
                cx,
            ));
        }
        if !self.appearance.sidebar
            && self.filter != 4
            && self.books.iter().any(|book| book.trashed)
        {
            bar = bar.child(tool("trash", Action::Filter(4), false, p, cx));
        }
        bar.child(search)
            .child(btn("导入", "add", Action::Pick, true, p, cx))
    }
    fn empty_shelf(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let size = (width / 5.1).clamp(90., 148.);
        let mut books = row().justify_center().gap(px(18.)).mb(px(28.));
        for i in [1, 0, 2] {
            let w = if i == 0 { size } else { size * 0.82 };
            books = books.child(jacket(art::stock(i), None, w));
        }
        col()
            .size_full()
            .items_center()
            .justify_center()
            .pb_10()
            .child(books)
            .child(title("把想读的书带进来", 26., p.ink))
            .child(label("拖入 TXT、EPUB、CBZ 或图片 ZIP，开始离线阅读", 14., p.muted).mt_2())
            .child(
                row()
                    .mt_6()
                    .gap_3()
                    .child(btn("选择文件", "add", Action::Pick, true, p, cx))
                    .child(if self.books.iter().any(|b| b.trashed) {
                        btn("最近删除", "trash", Action::Filter(4), false, p, cx)
                    } else {
                        btn("同步书库", "sync", Action::Sync, false, p, cx)
                    }),
            )
    }
    fn feature(&self, b: &Book, width: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = b.revision > 0 || b.dirty;
        let number = art_number(b);
        let background = [0x0c2b45, 0x752819, 0x123b37][number];
        let cover = art::stock(number);
        let wide = width > 630.;
        let mut stage = self
            .book_target(afford("continue", Action::Open(b.id.clone()), cx), b, cx)
            .relative()
            .h(px(192.))
            .w_full()
            .flex_none()
            .rounded(px(17.))
            .overflow_hidden()
            .bg(rgb(background));
        let art_width = (width * 0.64).clamp(270., 655.);
        let shift = if number == 0 { 0.63 } else { 0.68 };
        stage = stage
            .child(
                div()
                    .absolute()
                    .top(px(96. - art_width * 1.48 * shift))
                    .right_0()
                    .w(px(art_width))
                    .h(px(art_width * 1.48))
                    .child(img(cover).size_full().object_fit(ObjectFit::Cover)),
            )
            .child(div().absolute().inset_0().bg(linear_gradient(
                90.,
                linear_color_stop(rgba((background << 8) | 0xff), 0.40),
                linear_color_stop(rgba(background << 8), 0.84),
            )));
        // The parent content mask is rectangular in GPUI. Cap the illustration
        // at the same radius as its containing surface, without resizing the art.
        for (i, path) in [
            "M0 0H16A16 16 0 0 0 0 16Z",
            "M16 0V16A16 16 0 0 0 0 0Z",
            "M0 16V0A16 16 0 0 0 16 16Z",
            "M16 16H0A16 16 0 0 0 16 0Z",
        ]
        .iter()
        .enumerate()
        {
            stage=stage.child(svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="{path}"/></svg>"#).as_bytes())
                .absolute().size(px(16.)).text_color(rgb(p.window))
                .when(i<2,|s|s.top_0()).when(i>=2,|s|s.bottom_0())
                .when(i%2==0,|s|s.left_0()).when(i%2==1,|s|s.right_0()));
        }
        stage = stage.child(
            self.more(b, "feature-actions", true, p, cx)
                .absolute()
                .top(px(14.))
                .right(px(14.)),
        );
        let title_width = (width * 0.53).clamp(160., 480.);
        let text = if b.conflict.is_some() {
            "选择进度"
        } else if active {
            "继续阅读"
        } else {
            "打开书籍"
        };
        stage.child(
            col()
                .relative()
                .px(px(if wide { 28. } else { 20. }))
                .justify_center()
                .h_full()
                .w(px(title_width))
                .child(
                    row()
                        .gap(px(7.))
                        .child(glyph(if active { "clock" } else { "book" }, 15., 0xe1e8f2))
                        .child(title(
                            if active {
                                "上次阅读"
                            } else {
                                "最近添加"
                            },
                            12.,
                            0xe1e8f2,
                        )),
                )
                .child(
                    title(b.title.clone(), if wide { 29. } else { 23. }, 0xffffff)
                        .mt(px(6.))
                        .truncate(),
                )
                .child(
                    label(
                        if active {
                            reading_pos(b)
                        } else {
                            format!(
                                "{}    {} {}",
                                b.format.to_uppercase(),
                                b.parts,
                                if b.comic() { "页" } else { "节" }
                            )
                        },
                        13.,
                        0xe1e8f2,
                    )
                    .truncate()
                    .mt(px(2.)),
                )
                .child(
                    row()
                        .mt(px(19.))
                        .gap_4()
                        .child(
                            row()
                                .flex_none()
                                .rounded(px(8.))
                                .px(px(14.))
                                .h(px(33.))
                                .gap_2()
                                .bg(rgb(0xfafbfd))
                                .child(title(text, 13., background))
                                .child(glyph("right", 14., background)),
                        )
                        .when(wide && active, |d| {
                            d.child(
                                div()
                                    .w(px(85.))
                                    .child(meter(progress(b), 0xffffff, 0x8c96a4)),
                            )
                            .child(label(
                                format!("{:.0}%", 100. * progress(b)),
                                12.,
                                0xf7f9fe,
                            ))
                        }),
                ),
        )
    }
    fn tile(
        &self,
        b: &Book,
        index: usize,
        w: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let at = reading_pos(b);
        let info = if b.conflict.is_some() {
            at
        } else if b.dirty || b.revision != 0 {
            format!(
                "{}   ·   {:.0}%",
                b.format.to_uppercase(),
                100. * progress(b)
            )
        } else {
            format!("{}   ·   未读", b.format.to_uppercase())
        };
        self.book_target(
            afford(("tile", index), Action::Open(b.id.clone()), cx),
            b,
            cx,
        )
        .flex_col()
        .items_start()
        .w(px(w))
        .flex_none()
        .hover(|s| s.opacity(0.86))
        .child(self.cover(b, w))
        .child(
            title(b.title.clone(), 14., p.ink)
                .w_full()
                .truncate()
                .mt(px(13.)),
        )
        .child(
            row()
                .w_full()
                .gap(px(4.))
                .child(label(info, 12., p.faint).min_w_0().truncate())
                .when(b.mark_count > 0, |s| {
                    s.child(glyph("marked", 13., p.accent))
                })
                .child(div().flex_1())
                .child(self.more(b, ("tile-actions", index), false, p, cx)),
        )
    }
    fn list_item(
        &self,
        b: &Book,
        index: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let size = if b.bytes < 1048576 {
            format!("{:.1} KiB", b.bytes as f64 / 1024.)
        } else {
            format!("{:.1} MiB", b.bytes as f64 / 1048576.)
        };
        self.book_target(
            afford(("row", index), Action::Open(b.id.clone()), cx),
            b,
            cx,
        )
        .w_full()
        .rounded(px(10.))
        .py_3()
        .px_2()
        .gap_4()
        .hover(move |s| s.bg(rgb(p.field)))
        .child(self.cover(b, 43.))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(title(b.title.clone(), 15., p.ink).truncate())
                .child(label(
                    format!("{}     {size}", b.format.to_uppercase()),
                    12.,
                    p.faint,
                )),
        )
        .child(
            col()
                .w(px(134.))
                .gap_2()
                .child(label(reading_pos(b), 12., p.muted).truncate())
                .child(meter(progress(b), p.accent, p.rule)),
        )
        .child(self.more(b, ("row-actions", index), false, p, cx))
    }
    fn trashed_item(&self, b: &Book, index: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let info = if b.cloud_only {
            "恢复时从同步服务器下载".to_string()
        } else {
            format!("{}   ·   {} 个书签", b.format.to_uppercase(), b.mark_count)
        };
        row()
            .w_full()
            .py_3()
            .px_2()
            .gap_4()
            .child(self.cover(b, 43.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(title(b.title.clone(), 15., p.ink).truncate())
                    .child(label(info, 12., p.faint).truncate()),
            )
            .child(
                afford(
                    ("restore", index),
                    Action::Book(manage::Choice::Restore(b.id.clone())),
                    cx,
                )
                .gap_2()
                .rounded(px(9.))
                .px(px(13.))
                .h(px(34.))
                .bg(rgb(p.field))
                .hover(move |d| d.bg(rgb(p.active)))
                .child(glyph("restore", 16., p.accent))
                .child(title("恢复", 13., p.accent)),
            )
    }
    pub(super) fn shelf(&mut self, frame: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let width = frame - if self.appearance.sidebar { SIDE } else { 0. };
        let usable = width - 60.;
        let columns = ((usable + 26.) / 165.).floor().clamp(2., 9.) as usize;
        let q = self.search.value.trim().to_lowercase();
        let mut items = self
            .books
            .iter()
            .enumerate()
            .filter(|(_, b)| in_group(self.filter, b) && b.title.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if self.filter != 4 && self.appearance.reverse {
            items.reverse();
        }
        let limit = if self.appearance.list || self.filter == 4 {
            24
        } else {
            columns * 4
        };
        let total = items.len();
        let max_page = total.saturating_sub(1) / limit;
        self.shelf_page = self.shelf_page.min(max_page);
        let offset = self.shelf_page * limit;
        let items = &items[offset..total.min(offset + limit)];
        let need = items
            .iter()
            .map(|&i| &self.books[i])
            .chain(
                self.books
                    .iter()
                    .filter(|b| !b.trashed && (b.revision != 0 || b.dirty))
                    .take(3),
            )
            .filter(|b| !b.cloud_only && b.format != "txt")
            .map(|b| b.id.clone())
            .collect();
        self.request_covers(need, cx);
        let mut main = col()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(self.toolbar(width, p, cx));
        if let Some(cfg) = &self.sync.pending {
            main = main.child(
                sheet(p)
                    .mx(px(30.))
                    .mb_2()
                    .child(
                        label(
                            format!("将原书、书签和进度同步到 {}。改名、删除和恢复也会同步。本次连接仅在应用运行期间有效。", cfg.server),
                            13.,
                            p.ink,
                        )
                        .flex_1(),
                    )
                    .child(btn("取消", "", Action::Cancel, false, p, cx))
                    .child(btn("确认同步", "", Action::Accept, true, p, cx)),
            );
        }
        if self.books.iter().all(|b| b.trashed) && self.filter == 0 && q.is_empty() {
            main = main.child(self.empty_shelf(width, p, cx));
        } else {
            let mut body = div()
                .id(("shelf", offset + self.filter as usize))
                .flex_1()
                .min_h_0()
                .px(px(30.))
                .pt(px(10.))
                .pb(px(40.))
                .overflow_y_scroll();
            if q.is_empty()
                && self.filter == 0
                && offset == 0
                && let Some(b) = self
                    .books
                    .iter()
                    .find(|b| !b.trashed && (b.revision > 0 || b.dirty))
                    .or_else(|| self.books.iter().find(|b| !b.trashed))
            {
                body = body
                    .child(self.feature(b, usable, p, cx))
                    .child(div().h(px(23.)));
            }
            let mut modes = row().p(px(3.)).rounded(px(9.)).bg(rgb(p.field)).gap(px(2.));
            for (key, mode) in [("grid", false), ("list", true)] {
                let active = mode == self.appearance.list;
                modes = modes.child(
                    afford(key, Action::List(mode), cx)
                        .w(px(33.))
                        .h(px(25.))
                        .justify_center()
                        .rounded(px(6.))
                        .when(active, |s| s.bg(rgb(p.window)).shadow_sm())
                        .child(glyph(key, 16., if active { p.accent } else { p.muted })),
                );
            }
            let heading = if !q.is_empty() {
                "搜索结果"
            } else {
                match self.filter {
                    1 => "小说",
                    2 => "漫画",
                    3 => "有书签的书",
                    4 => "已移除的书籍",
                    _ => "我的书架",
                }
            };
            body = body.child(
                row()
                    .justify_between()
                    .mb(px(18.))
                    .child(row().gap_2().child(title(heading, 18., p.ink)).child(label(
                        format!("{total} 本"),
                        13.,
                        p.faint,
                    )))
                    .when(self.filter != 4, |d| {
                        d.child(
                            row()
                                .gap_3()
                                .child(
                                    afford("sort", Action::Reverse, cx)
                                        .p_1()
                                        .gap_1()
                                        .child(label(
                                            if self.appearance.reverse {
                                                "最早阅读"
                                            } else {
                                                "最近阅读"
                                            },
                                            12.,
                                            p.muted,
                                        ))
                                        .child(glyph("sort", 16., p.muted)),
                                )
                                .child(modes),
                        )
                    })
                    .when(self.filter == 4, |d| {
                        d.child(btn("返回书架", "back", Action::Filter(0), false, p, cx))
                    }),
            );
            if items.is_empty() {
                body = body.child(
                    label(
                        if q.is_empty() && self.filter == 4 {
                            "最近删除为空"
                        } else if q.is_empty() {
                            "这个分类下还没有书"
                        } else {
                            "没有找到匹配的书名"
                        },
                        15.,
                        p.muted,
                    )
                    .mt_10(),
                );
            }
            if self.filter == 4 {
                if !items.is_empty() {
                    body = body.child(
                        label(
                            "书签和进度已保留。恢复后，已连接的设备会在同步时重新显示这本书。",
                            13.,
                            p.muted,
                        )
                        .mb_3(),
                    );
                }
                for &i in items {
                    body = body.child(self.trashed_item(&self.books[i], i, p, cx));
                }
            } else if self.appearance.list {
                for &i in items {
                    body = body.child(self.list_item(&self.books[i], i, p, cx));
                }
            } else {
                let gap = if usable < 600. { 20. } else { 30. };
                let size = ((usable + gap) / columns as f32 - gap).min(172.);
                for chunk in items.chunks(columns) {
                    let mut shelves = row().gap(px(gap)).mb(px(26.));
                    for &i in chunk {
                        shelves = shelves.child(self.tile(&self.books[i], i, size, p, cx));
                    }
                    body = body.child(shelves);
                }
            }
            if max_page > 0 {
                let n = self.shelf_page;
                let mut paging = row().justify_center().gap_3();
                if n > 0 {
                    paging = paging.child(tool("left", Action::ShelfPage(n - 1), false, p, cx));
                }
                paging = paging.child(label(format!("{} / {}", n + 1, max_page + 1), 13., p.muted));
                if n < max_page {
                    paging = paging.child(tool("right", Action::ShelfPage(n + 1), false, p, cx));
                }
                body = body.child(paging);
            }
            main = main.child(body);
        }
        row()
            .size_full()
            .when(self.appearance.sidebar, |d| d.child(self.nav(p, cx)))
            .child(main)
    }
}
