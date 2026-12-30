//! Selection actions, the reader drawer, and per-book tools.
use super::*;
use std::time::Duration;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Pane {
    #[default]
    Contents,
    Find,
    Notes,
}

#[derive(Clone, Copy)]
pub(crate) enum Intent {
    Copy,
    Search,
    Dictionary,
    Translate,
    Share,
    Note,
}

pub(crate) enum Overlay {
    Format,
    Lookup(Point<Pixels>),
    Translate(String),
    Share(String),
    Note {
        range: TextRange,
        original: Option<String>,
        quote: String,
        underlined: bool,
    },
}

#[derive(Clone)]
pub(crate) enum Tool {
    Format,
    Close,
    ClosePanel,
    Tab(Pane),
    FocusQuery,
    ClearQuery,
    Hit(usize),
    GoNote(usize),
    EditNote(usize),
    Underline,
    Lookup,
    Text(Intent),
    SaveNote,
    DeleteNote,
    ToggleLine,
    OpenTranslate,
    CopyExcerpt,
    Export,
    Chapter(i32),
    Seek(f32),
    Spacing(f32),
    Margin(i32),
    AutoMargin,
    Face(Face),
    Page(Turn),
    Indent,
    Gap,
    ComicFit(bool),
    ComicRtl(bool),
    Reset,
}

#[derive(Default)]
pub(crate) struct ReaderTools {
    pub pane: Pane,
    pub overlay: Option<Overlay>,
    pub query: search::Search,
    pub draft: search::Search,
    pub hits: Arc<Vec<Passage>>,
    pub current: Option<usize>,
    pub more: bool,
    pub searching: bool,
    pub lists: UniformListScrollHandle,
    pub reveal: Option<TextRange>,
    pub wheel: f32,
    pub last_turn: Option<std::time::Instant>,
    pub last_gesture: Option<std::time::Instant>,
    pub scrub: Option<f32>,
    pub progress_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    pub format_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    search_task: Option<Task<()>>,
}

impl Reading {
    pub fn seek_part(&self, fraction: f32) -> u32 {
        let n = fraction.clamp(0., 1.) * self.book.parts as f32;
        // Comics report the end of a page, prose reports an anchor within a part.
        let part = if self.book.comic() {
            n.ceil() - 1.
        } else {
            n.floor()
        };
        (part as u32).min(self.book.parts - 1)
    }
}

impl Reader {
    pub(crate) fn editing_note(&self) -> bool {
        matches!(self.tools.overlay, Some(Overlay::Note { .. }))
    }

    pub(crate) fn editing_query(&self) -> bool {
        self.reading.is_some()
            && self.panel_visible()
            && self.tools.pane == Pane::Find
            && self.tools.query.editing
            && self.tools.overlay.is_none()
    }

    pub(crate) fn open_pane(&mut self, pane: Pane, w: &mut Window, cx: &mut Context<Self>) {
        self.tools.overlay = None;
        self.tools.pane = pane;
        self.tools.query.blur();
        self.panel = true;
        self.set_immersive(false, w);
        if let Some(flow) = &mut self.flow {
            flow.copy_menu = None;
        }
        match pane {
            Pane::Find => {
                self.tools.query.editing = true;
                self.tools.query.select_all();
                w.focus(&self.focus, cx);
            }
            Pane::Contents => {
                if let Some(r) = &self.reading {
                    self.reveal_chapter(r);
                }
            }
            Pane::Notes => self.tools.lists = UniformListScrollHandle::new(),
        }
        cx.notify();
    }

    pub(crate) fn find_in_book(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.reading.as_ref() else {
            return;
        };
        let id = r.book.id.clone();
        let needle = self.tools.query.value.trim().to_owned();
        let root = self.root.clone();
        self.tools.search_task = None;
        self.tools.hits = Default::default();
        self.tools.lists = UniformListScrollHandle::new();
        self.tools.current = None;
        self.tools.more = false;
        self.tools.searching = !needle.is_empty();
        cx.notify();
        if needle.is_empty() || self.tools.query.composing() {
            return;
        }
        self.tools.search_task = Some(cx.spawn(async move |this, cx| {
            if !cx.background_executor().is_test() {
                cx.background_executor()
                    .timer(Duration::from_millis(155))
                    .await;
            }
            let result = cx
                .background_executor()
                .spawn(async move { Library::open(root)?.search_text(&id, &needle) })
                .await;
            this.update(cx, |s, cx| {
                s.tools.searching = false;
                match result {
                    Ok(page) => {
                        s.tools.hits = Arc::new(page.hits);
                        s.tools.more = page.more;
                    }
                    Err(e) => s.notice = format!("搜索失败 · {e:#}"),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Only the user's explicit command reaches a system picker or translator.
    pub(crate) fn receive_text(
        &mut self,
        intent: Intent,
        text: String,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            return;
        }
        let Some(r) = self.reading.as_ref() else {
            return;
        };
        let Some(span) = self
            .flow
            .as_ref()
            .and_then(|f| f.selected())
            .map(|sel| sel.span())
        else {
            return;
        };
        self.tools.overlay = None;
        self.tools.query.blur();
        match intent {
            Intent::Copy => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Intent::Search => {
                self.tools.query = search::Search::selected(
                    &text.split_whitespace().collect::<Vec<_>>().join(" "),
                );
                let end = self.tools.query.value.floor_char_boundary(1024);
                self.tools.query.value.truncate(end);
                self.tools.query.move_to_end();
                self.find_in_book(cx);
                self.panel = true;
                self.tools.pane = Pane::Find;
                self.tools.query.editing = false;
            }
            Intent::Dictionary => {
                if !native::present(native::Service::Dictionary, &text, at, cx) {
                    self.notice = "系统词典不可用，请使用书内查找".into();
                }
            }
            Intent::Translate => {
                if !native::present(native::Service::Translate, &text, at, cx) {
                    self.tools.overlay = Some(Overlay::Translate(text));
                }
            }
            Intent::Share => {
                let excerpt = format!(
                    "{text}\n\n——《{}》 · {}",
                    r.book.title,
                    r.toc.label(span.start.part)
                );
                if !native::present(native::Service::Share, &excerpt, at, cx) {
                    self.tools.overlay = Some(Overlay::Share(excerpt));
                }
            }
            Intent::Note => {
                let original = r.annotations.iter().find(|a| a.entry.range == span);
                self.start_note(
                    span,
                    original.map(|a| a.entry.id.clone()),
                    original.map(|a| a.entry.note.clone()).unwrap_or_default(),
                    original.is_some_and(|a| a.entry.underline),
                    text,
                );
            }
        }
        cx.notify();
    }

    fn start_note(
        &mut self,
        range: TextRange,
        original: Option<String>,
        note: String,
        underlined: bool,
        text: String,
    ) {
        self.tools.query.blur();
        self.tools.draft = search::Search::selected(&note);
        self.tools.draft.multiline = true;
        self.tools.draft.move_to_end();
        self.tools.overlay = Some(Overlay::Note {
            range,
            original,
            underlined,
            quote: text
                .chars()
                .take(160)
                .collect::<String>()
                .replace('\n', " "),
        });
    }

    fn save_passage(
        &mut self,
        range: TextRange,
        previous: Option<String>,
        line: bool,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self.reading.as_ref() else {
            return;
        };
        let root = self.root.clone();
        let id = r.book.id.clone();
        self.schedule(cx);
        self.job(
            cx,
            move || {
                let mut lib = Library::open(root)?;
                lib.save_annotation(&id, previous.as_deref(), range, line, &text)?;
                lib.annotations(&id)
            },
            |s, notes| {
                if let Some(r) = &mut s.reading {
                    r.annotations = Arc::new(notes);
                }
                if let Some(flow) = &mut s.flow {
                    flow.clear_selection();
                }
                s.tools.draft = Default::default();
                s.tools.overlay = None;
            },
        );
    }

    pub(crate) fn tool_action(&mut self, tool: Tool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = &self.reading else {
            return;
        };
        if !matches!(tool, Tool::FocusQuery | Tool::ClearQuery) {
            self.tools.query.blur();
        }
        match tool {
            Tool::Format => {
                self.tools.overlay = if matches!(self.tools.overlay, Some(Overlay::Format)) {
                    None
                } else {
                    Some(Overlay::Format)
                };
                if let Some(f) = &mut self.flow {
                    f.copy_menu = None;
                }
            }
            Tool::Tab(tab) => self.open_pane(tab, w, cx),
            Tool::ClosePanel => {
                self.panel = false;
                self.tools.overlay = None;
            }
            Tool::FocusQuery => {
                self.tools.query.editing = true;
                w.focus(&self.focus, cx);
            }
            Tool::ClearQuery => {
                self.tools.query = search::Search::selected("");
                self.find_in_book(cx);
            }
            Tool::Hit(index) => {
                let Some(hit) = self.tools.hits.get(index) else {
                    return;
                };
                self.tools.current = Some(index);
                self.tools.reveal = Some(hit.range);
                self.tools
                    .lists
                    .scroll_to_item(index, ScrollStrategy::Nearest);
                if self.compact() {
                    self.panel = false;
                }
                self.load(r.book.id.clone(), Some(hit.range.start), w, cx);
            }
            Tool::GoNote(index) | Tool::EditNote(index) => {
                let Some(saved) = r.annotations.get(index) else {
                    return;
                };
                let a = &saved.entry;
                if matches!(tool, Tool::EditNote(_)) {
                    self.start_note(
                        a.range,
                        Some(a.id.clone()),
                        a.note.clone(),
                        a.underline,
                        saved.excerpt.clone(),
                    );
                } else {
                    self.tools.reveal = Some(a.range);
                    if self.compact() {
                        self.panel = false;
                    }
                    self.load(r.book.id.clone(), Some(a.range.start), w, cx);
                }
            }
            Tool::Underline => {
                let Some(sel) = self.flow.as_ref().and_then(|f| f.selected()) else {
                    return;
                };
                let range = sel.span();
                let entry = r
                    .annotations
                    .iter()
                    .find(|a| a.entry.range == range)
                    .map(|a| &a.entry);
                self.save_passage(
                    range,
                    entry.map(|a| a.id.clone()),
                    !entry.is_some_and(|a| a.underline),
                    entry.map(|a| a.note.clone()).unwrap_or_default(),
                    cx,
                );
            }
            Tool::Lookup => {
                if let Some(at) = self.flow.as_ref().and_then(|f| f.copy_menu) {
                    self.tools.overlay = Some(Overlay::Lookup(at));
                }
            }
            Tool::Text(intent) => {
                if matches!(intent, Intent::Search) {
                    self.set_immersive(false, w);
                }
                self.use_text(intent, w, cx);
            }
            Tool::ToggleLine => {
                if let Some(Overlay::Note { underlined, .. }) = &mut self.tools.overlay {
                    *underlined = !*underlined;
                }
            }
            Tool::SaveNote | Tool::DeleteNote => {
                if let Some(Overlay::Note {
                    range,
                    original,
                    underlined,
                    ..
                }) = &self.tools.overlay
                {
                    let remove = matches!(tool, Tool::DeleteNote);
                    let text = if remove {
                        String::new()
                    } else {
                        self.tools.draft.value.trim().to_owned()
                    };
                    if !remove && text.is_empty() && !*underlined {
                        return;
                    }
                    self.save_passage(*range, original.clone(), !remove && *underlined, text, cx);
                }
            }
            Tool::OpenTranslate => {
                if let Some(Overlay::Translate(text)) = &self.tools.overlay {
                    if text.len() <= 1500 {
                        let escaped = percent_encoding::utf8_percent_encode(
                            text,
                            percent_encoding::NON_ALPHANUMERIC,
                        );
                        if !cx.is_test() {
                            cx.open_url(&format!("https://translate.google.com/?sl=auto&tl=zh-CN&text={escaped}&op=translate"));
                        }
                        self.tools.overlay = None;
                    } else {
                        self.notice = "请选取短一些的段落".into();
                    }
                }
            }
            Tool::CopyExcerpt | Tool::Export => {
                if let Some(Overlay::Share(text) | Overlay::Translate(text)) =
                    self.tools.overlay.take()
                {
                    if matches!(tool, Tool::CopyExcerpt) {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    } else {
                        let path = directories::UserDirs::new()
                            .map(|p| p.home_dir().to_owned())
                            .unwrap_or_default();
                        let choice = cx.prompt_for_new_path(&path, Some("阅读摘录.txt"));
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(path))) = choice.await {
                                let result = cx
                                    .background_executor()
                                    .spawn(async move {
                                        use std::io::Write;
                                        std::fs::File::create_new(path)?.write_all(text.as_bytes())
                                    })
                                    .await;
                                if let Err(e) = result {
                                    this.update(cx, |s, cx| {
                                        s.notice = format!("摘录未导出 · {e}");
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            }
                        })
                        .detach();
                    }
                }
            }
            Tool::Chapter(direction) => {
                let at = r.toc.index(r.page.position.part);
                if let Some(ix) = at.checked_add_signed(direction as isize)
                    && let Some((part, _)) = r.toc.items.get(ix)
                {
                    self.load(
                        r.book.id.clone(),
                        Some(Location {
                            part: *part,
                            offset: 0,
                        }),
                        w,
                        cx,
                    );
                }
            }
            Tool::Seek(fraction) => {
                let part = r.seek_part(fraction);
                let within = (fraction * r.book.parts as f32 - part as f32).clamp(0., 1.);
                self.load_at(
                    r.book.id.clone(),
                    Some(Location { part, offset: 0 }),
                    Some(within),
                    w,
                    cx,
                );
            }
            Tool::Spacing(delta) => {
                self.appearance.spacing = ((self.appearance.spacing + delta) * 100.)
                    .round()
                    .clamp(125., 250.)
                    / 100.
            }
            Tool::Face(face) => self.appearance.face = face,
            Tool::Page(mode) => {
                self.appearance.turn = mode;
                self.tools.wheel = 0.;
                self.tools.last_gesture = None;
                self.tools.last_turn = None;
                if let Some(f) = &self.flow {
                    let h = f.scroll();
                    h.set_offset(point(
                        px(0.),
                        (h.offset().y / f.line_height).ceil() * f.line_height,
                    ));
                }
            }
            Tool::AutoMargin => self.appearance.margin = None,
            Tool::Margin(delta) => {
                let width = self.available_width();
                self.appearance.margin = Some(
                    (self.appearance.margin_for(width) + delta as f32)
                        .clamp(6., appearance::Appearance::max_margin(width))
                        as u16,
                );
            }
            Tool::Indent => self.appearance.indent = !self.appearance.indent,
            Tool::ComicFit(fit) => self.appearance.fit_width = fit,
            Tool::ComicRtl(rtl) => self.appearance.rtl = rtl,
            Tool::Gap => self.appearance.paragraph_gap = !self.appearance.paragraph_gap,
            Tool::Reset => {
                let a = &mut self.appearance;
                *a = appearance::Appearance {
                    sidebar: a.sidebar,
                    night: a.night,
                    reverse: a.reverse,
                    list: a.list,
                    fit_width: a.fit_width,
                    rtl: a.rtl,
                    ..Default::default()
                };
            }
            Tool::Close => {
                self.tools.overlay = None;
                self.tools.draft = Default::default();
                if let Some(flow) = &mut self.flow {
                    flow.copy_menu = None;
                }
            }
        }
    }
}
