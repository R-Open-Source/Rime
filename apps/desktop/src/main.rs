#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use anyhow::{Context as _, Result, ensure};
use appearance::{Face, Turn};
use gpui::{prelude::*, *};
use gpui_platform::application;
use rime_core::{
    Book, Bookmark, Layout, Library, Location, Page, Passage, SavedAnnotation, TextRange,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tools::{Intent, Pane, Tool};

mod appearance;
mod art;
mod flow;
#[cfg(target_os = "macos")]
mod mac_menu;
mod manage;
mod motion;
mod native;
mod progress;
mod search;
#[cfg(feature = "online")]
mod sync;
mod tools;
mod ui;
mod updates;
#[cfg(feature = "visual-tests")]
mod visual;

struct Reading {
    book: Book,
    page: Page,
    marks: Vec<Bookmark>,
    annotations: Arc<Vec<SavedAnnotation>>,
    toc: Arc<rime_core::Outline>,
    image: Option<Arc<RenderImage>>,
}
#[derive(Clone)]
enum Action {
    Pick,
    Book(manage::Choice),
    Open(String),
    Home,
    Prev,
    Next,
    Jump(Location),
    Mark,
    Panel,
    FocusMode,
    CopyText,
    ClearSelection,
    DismissCopyMenu,
    SelectChapter,
    Front,
    Line(i32),
    Night,
    Size(i32),
    Filter(u8),
    Resolve(bool),
    Sidebar,
    List(bool),
    Search,
    Clear,
    ShelfPage(usize),
    Tool(Tool),
    Dismiss,
    Update(updates::Command),
    Reverse,
    #[cfg(feature = "online")]
    Reign(sync::Command),
}

struct Reader {
    search: search::Search,
    name: search::Search,
    popup: Option<manage::Popup>,
    undo: Option<String>,
    hovered: Option<String>,
    art: art::Art,
    appearance: appearance::Appearance,
    tools: tools::ReaderTools,
    motion: motion::Motion,
    viewport: Size<Pixels>,
    compact_nav: bool,
    shelf_page: usize,
    #[cfg(feature = "online")]
    sync: sync::Connection,
    updates: updates::Updater,
    root: PathBuf,
    focus: FocusHandle,
    books: Vec<Book>,
    reading: Option<Reading>,
    flow: Option<flow::Flow>,
    toc_scroll: UniformListScrollHandle,
    front_open: bool,
    progress: progress::Progress,
    flush_task: Option<Task<()>>,
    comic_wheel: f32,
    comic_strip: ScrollHandle,
    last_wheel_turn: Option<std::time::Instant>,
    busy: bool,
    panel: bool,
    immersive: bool,
    filter: u8,
    notice: String,
    stale: Vec<Arc<RenderImage>>,
}
impl Reader {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        root: PathBuf,
        paths: Vec<PathBuf>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut r = Self {
            search: Default::default(),
            name: Default::default(),
            popup: None,
            undo: None,
            hovered: None,
            art: Default::default(),
            appearance: appearance::Appearance::load(&root),
            updates: updates::Updater::load(&root),
            tools: Default::default(),
            motion: Default::default(),
            viewport: window.viewport_size(),
            compact_nav: false,
            shelf_page: 0,
            #[cfg(feature = "online")]
            sync: sync::Connection::new(),
            root,
            focus,
            books: vec![],
            reading: None,
            flow: None,
            toc_scroll: UniformListScrollHandle::new(),
            front_open: false,
            progress: Default::default(),
            flush_task: None,
            comic_wheel: 0.,
            comic_strip: ScrollHandle::new(),
            last_wheel_turn: None,
            busy: false,
            panel: false,
            immersive: false,
            filter: 0,
            notice: String::new(),
            stale: vec![],
        };
        // Refresh on return to a connected shelf without a polling timer.
        // Never change the current chapter or disrupt a title being edited.
        #[cfg(feature = "online")]
        cx.observe_window_activation(window, |s, window, cx| {
            if window.is_window_active()
                && !s.updates.shown
                && s.reading.is_none()
                && s.popup.is_none()
                && !s.busy
                && !s.sync.shown
                && s.sync.connected_and_idle()
            {
                s.synchronize(cx);
                cx.notify();
            }
        })
        .detach();
        cx.on_app_quit(|s, cx| {
            let progress = s.progress.clone();
            let root = s.root.clone();
            cx.background_spawn(async move {
                let _ = progress.flush(&root);
            })
        })
        .detach();
        #[cfg(target_os = "macos")]
        if !cx.is_test() {
            let reader = cx.weak_entity();
            mac_menu::install(cx, reader);
        }
        r.start_updater(window, cx);
        r.library(paths, cx);
        #[cfg(feature = "online")]
        if !cx.is_test() {
            r.restore_account(cx);
        }
        r
    }
    fn library(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let paths_empty = paths.is_empty();
        let root = self.root.clone();
        self.job(
            cx,
            move || {
                let mut lib = Library::open(root)?;
                let mut errors = vec![];
                for path in paths {
                    if let Err(e) = lib.import(&path) {
                        errors.push(format!(
                            "{e:#} · {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                }
                Ok((lib.inventory()?, errors.join("    ")))
            },
            move |s, (books, err)| {
                s.books = books;
                if !paths_empty {
                    s.filter = 0;
                    s.search = Default::default();
                }
                s.notice = err;
                s.close();
                s.shelf_page = 0;
            },
        );
    }
    fn close(&mut self) {
        if let Some(mut old) = self.reading.take()
            && let Some(img) = old.image.take()
        {
            self.stale.push(img);
        }
        self.tools = Default::default();
        self.flow = None;
        self.front_open = false;
        self.panel = false;
        self.search.editing = false;
    }
    fn job<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.notice.clear();
        self.undo = None;
        cx.notify();
        let progress = self.progress.clone();
        let root = self.root.clone();
        let task = cx.background_spawn(async move {
            progress.flush(&root)?;
            work()
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, move |s, cx| {
                s.busy = false;
                match result {
                    Ok(value) => {
                        done(s, value);
                        s.finish_upgrade(cx);
                        if s.reading.is_none() || s.reading.as_ref().is_some_and(|r| r.book.dirty) {
                            s.schedule(cx);
                        }
                    }
                    Err(e) => s.notice = format!("{e:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn panel_visible(&self) -> bool {
        self.panel && !self.immersive
    }

    fn set_immersive(&mut self, on: bool, _window: &Window) {
        if self.immersive == on {
            return;
        }
        self.immersive = on;
        self.tools.overlay = None;
        self.tools.query.blur();
        if let Some(flow) = &mut self.flow {
            flow.copy_menu = None;
        }
        #[cfg(target_os = "macos")]
        _window.set_native_titlebar_visibility(!on);
        if self.panel_visible()
            && let Some(r) = &self.reading
        {
            self.reveal_chapter(r);
        }
    }

    fn layout(&self, window: &Window) -> Layout {
        let sz = window.viewport_size();
        let width =
            (f32::from(sz.width) - 116. - if self.docked() { 240. } else { 0. }).clamp(120., 780.);
        Layout {
            columns: (width / (self.appearance.font as f32 * 0.56)).floor() as usize,
            rows: ((f32::from(sz.height) - 242.)
                / (self.appearance.font as f32 * self.appearance.spacing))
                .max(2.) as usize,
        }
    }
    fn load(&mut self, id: String, at: Option<Location>, window: &Window, cx: &mut Context<Self>) {
        self.load_at(id, at, None, window, cx);
    }
    fn load_at(
        &mut self,
        id: String,
        at: Option<Location>,
        within: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.root.clone();
        let layout = self.layout(window);
        let width = (f32::from(window.viewport_size().width) * window.scale_factor())
            .clamp(640., 3200.) as u32;
        self.job(
            cx,
            move || {
                let lib = Library::open(root)?;
                let book = lib.book(&id)?;
                ensure!(!book.trashed, "这本书已移至最近删除");
                let toc = Arc::new(lib.outline(&book)?);
                let mut anchor = toc.open_at(&book, at);
                let source = if book.comic() {
                    None
                } else {
                    let text = flow::Source::read(&lib, &book, anchor.part)?;
                    if let Some(fraction) = within {
                        anchor.offset = text.offset_at(fraction);
                    }
                    Some(text)
                };
                let mut page = lib.page(&id, anchor, layout)?;
                if let Some(text) = &source {
                    page.position = anchor;
                    page.fraction = text.fraction(anchor);
                }
                let image = page
                    .image
                    .as_deref()
                    .map(|p| decode(p, width))
                    .transpose()?;
                lib.displayed(&id, anchor, &page, at.is_some() || anchor != book.position)?;
                let book = lib.book(&id)?;
                let marks = lib.marks(&id)?;
                let annotations = Arc::new(lib.annotations(&id)?);
                Ok((
                    Reading {
                        book,
                        page,
                        marks,
                        annotations,
                        toc,
                        image,
                    },
                    source,
                ))
            },
            |s, (reading, source)| {
                s.flow = source.map(flow::Flow::new);
                s.tools.overlay = None;
                s.tools.query.blur();
                if let Some(span) = s.tools.reveal.take()
                    && let Some(flow) = &mut s.flow
                {
                    flow.select_span(span);
                }
                s.comic_strip = ScrollHandle::new();
                s.comic_wheel = 0.;
                let active = reading.toc.index(reading.page.position.part);
                if active < reading.toc.front {
                    s.front_open = true;
                }
                if s.reading.is_none() {
                    s.toc_scroll = UniformListScrollHandle::new();
                }
                s.reveal_chapter(&reading);

                if let Some(mut old) = s.reading.replace(reading)
                    && let Some(img) = old.image.take()
                {
                    s.stale.push(img);
                }
            },
        );
    }
    #[cfg(not(feature = "online"))]
    fn schedule(&mut self, _: &mut Context<Self>) {}

    fn account_open(&self) -> bool {
        #[cfg(feature = "online")]
        {
            self.sync.shown
        }
        #[cfg(not(feature = "online"))]
        {
            false
        }
    }
    fn syncing(&self) -> bool {
        #[cfg(feature = "online")]
        {
            self.sync.active || self.sync.saving
        }
        #[cfg(not(feature = "online"))]
        {
            false
        }
    }

    fn perform(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "online")]
        if self.sync.shown && !matches!(action, Action::Reign(_)) {
            return;
        }
        if let Action::Update(cmd) = action {
            self.update_action(cmd, cx);
            return;
        }
        if self.busy || self.updates.shown {
            return;
        }
        let root = self.root.clone();
        if let Action::Book(choice) = action {
            self.choose_action(choice, window, cx);
            return;
        }
        if self.popup.is_some() {
            return;
        }
        if !matches!(action, Action::Search) {
            self.search.blur();
        }
        if matches!(action, Action::Mark) {
            self.schedule(cx);
        }
        let previous = self.appearance;
        match action {
            #[cfg(feature = "online")]
            Action::Reign(cmd) => self.account_command(cmd, cx),
            Action::Home => self.library(vec![], cx),
            Action::Open(id) => {
                self.compact_nav = false;
                self.load(id, None, window, cx);
            }
            Action::Filter(n) => {
                self.compact_nav = false;
                self.hovered = None;
                self.undo = None;
                self.notice.clear();
                self.filter = n;
                self.shelf_page = 0;
                self.search = Default::default();
            }
            Action::Sidebar => {
                if self.compact() {
                    self.compact_nav = !self.compact_nav;
                } else {
                    self.appearance.sidebar = !self.appearance.sidebar;
                }
            }
            Action::Search => {
                self.search.editing = true;
                window.focus(&self.focus, cx);
            }
            Action::Clear => self.search = Default::default(),
            Action::Reverse => {
                self.appearance.reverse = !self.appearance.reverse;
                self.shelf_page = 0;
            }
            Action::Dismiss => {
                self.undo = None;
                self.notice.clear();
                #[cfg(feature = "online")]
                self.sync.status.clear();
            }
            Action::Tool(tool) => self.tool_action(tool, window, cx),
            Action::List(on) => self.appearance.list = on,
            Action::ShelfPage(n) => self.shelf_page = n,
            Action::Pick => {
                let choice = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some("导入书籍".into()),
                });
                cx.spawn(async move |this, cx| {
                    let paths = choice.await;
                    this.update(cx, |s, cx| match paths {
                        Ok(Ok(Some(p))) => s.library(p, cx),
                        Ok(Ok(None)) => {}
                        _ => {
                            s.notice = "未能打开文件选择器，可拖放书籍导入".into();
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            Action::Night => self.appearance.night = !self.appearance.night,
            Action::Size(delta) => {
                self.appearance.font = (self.appearance.font + delta).clamp(10, 42)
            }
            Action::CopyText => self.use_text(Intent::Copy, window, cx),
            Action::SelectChapter => self.select_chapter(cx),
            Action::ClearSelection => {
                if let Some(flow) = &mut self.flow {
                    flow.clear_selection();
                }
            }
            Action::DismissCopyMenu => {
                if let Some(flow) = &mut self.flow {
                    flow.copy_menu = None;
                }
            }
            Action::FocusMode => {
                if self.reading.is_some() {
                    self.set_immersive(!self.immersive, window);
                }
            }
            Action::Panel => {
                self.tools.overlay = None;
                self.tools.query.blur();
                self.panel = !self.panel_visible() || self.tools.pane != Pane::Contents;
                self.tools.pane = Pane::Contents;
                if self.immersive {
                    self.set_immersive(false, window);
                } else if self.panel
                    && let Some(r) = &self.reading
                {
                    self.reveal_chapter(r);
                }
            }
            Action::Front => self.front_open = !self.front_open,
            Action::Line(amount) => self.move_text(amount, false, cx),
            Action::Next | Action::Prev if self.flow.is_some() => self.move_text(
                if matches!(action, Action::Next) {
                    1
                } else {
                    -1
                },
                true,
                cx,
            ),
            a => {
                let Some(r) = &self.reading else {
                    return;
                };
                let id = r.book.id.clone();
                match a {
                    Action::Mark => {
                        let label = if r.book.comic() {
                            format!("第 {} 页", r.page.position.part + 1)
                        } else {
                            r.page.text.chars().take(28).collect()
                        };
                        let at = r.page.position;
                        self.job(
                            cx,
                            move || {
                                let mut l = Library::open(root)?;
                                l.toggle_mark(&id, at, &label)?;
                                l.marks(&id)
                            },
                            |s, marks| {
                                if let Some(r) = &mut s.reading {
                                    r.marks = marks;
                                }
                            },
                        );
                    }
                    Action::Resolve(local) => {
                        self.job(
                            cx,
                            move || {
                                let l = Library::open(root)?;
                                l.resolve(&id, local)?;
                                l.inventory()
                            },
                            |s, books| {
                                s.close();
                                s.books = books;
                            },
                        );
                    }
                    _ => {
                        let to = match a {
                            Action::Prev => r.page.prev,
                            Action::Next => r.page.next,
                            Action::Jump(pos) => Some(pos),
                            _ => None,
                        };
                        if let Some(at) = to {
                            if self.compact() && matches!(a, Action::Jump(_)) {
                                self.panel = false;
                            }
                            self.load(id, Some(at), window, cx);
                        }
                    }
                }
            }
        }
        if self.appearance != previous
            && let Err(error) = self.appearance.save(&self.root)
        {
            self.notice = format!("未能保存外观设置 · {error}");
        }
        cx.notify();
    }
}

fn decode(path: &Path, width: u32) -> Result<Arc<RenderImage>> {
    use image::{ImageReader, Limits};
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(30000);
    limits.max_alloc = Some(160 << 20);
    reader.limits(limits);
    let picture = reader.decode().context("无法显示漫画页")?;
    ensure!(picture.width() > 0 && picture.height() > 0, "图片尺寸无效");
    let mut rgba = if picture.width() > width || picture.height() > 4800 {
        picture.thumbnail(width, 4800).into_rgba8()
    } else {
        picture.into_rgba8()
    };
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

// Open an existing library in place so its database, originals and preferences stay together.
fn library_root(legacy: PathBuf, current: PathBuf) -> PathBuf {
    if legacy.join("library.sqlite3").is_file() && !current.join("library.sqlite3").is_file() {
        legacy
    } else {
        current
    }
}

fn main() -> Result<()> {
    if std::env::args_os().len() == 2
        && std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--edition")
    {
        println!(
            "{}",
            if cfg!(feature = "online") {
                "online"
            } else {
                "offline"
            }
        );
        return Ok(());
    }
    // The packaged executable must pass through the system loader before
    // publication. A version query never opens a window or a user library.
    if std::env::args_os().len() == 2
        && std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--version")
    {
        println!("Rime {}", rime_core::updates::CURRENT);
        return Ok(());
    }
    #[cfg(feature = "visual-tests")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-appearance")) {
        return visual::run(std::env::args_os().nth(2).map(PathBuf::from));
    }
    let root = std::env::var_os("RIME_HOME")
        .or_else(|| std::env::var_os("RREAD_HOME"))
        .map(PathBuf::from)
        .or_else(|| {
            let data = |name| {
                directories::ProjectDirs::from("io", "AyasukaRan", name)
                    .map(|d| d.data_local_dir().to_path_buf())
            };
            Some(library_root(data("rRead")?, data("Rime")?))
        })
        .context("未找到数据目录")?;
    let paths = std::env::args_os().skip(1).map(PathBuf::from).collect();
    application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1080.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                #[cfg(target_os = "linux")]
                app_id: Some("io.github.ayasukaran.rread".into()),
                #[cfg(target_os = "linux")]
                icon: Some(Arc::new(
                    image::load_from_memory(include_bytes!("../icons/rime.png"))
                        .expect("bundled Rime icon")
                        .into_rgba8(),
                )),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(320.), px(360.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Rime".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: Some(point(px(20.), px(21.))),
                }),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| Reader::new(window, cx, root, paths)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::library_root;
    use rime_core::Library;

    #[test]
    fn rename_reopens_an_existing_library_without_copying_or_merging() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let old = temp.path().join("rRead");
        let new = temp.path().join("Rime");
        let root = || library_root(old.clone(), new.clone());
        assert_eq!(root(), new);
        let file = temp.path().join("sample.txt");
        std::fs::write(&file, "第一章 灯\n夜里又下起了雨。")?;
        let book = Library::open(&old)?.import(file)?;
        assert_eq!(root(), old);
        assert_eq!(Library::open(root())?.books()?[0].id, book.id);
        assert!(!new.exists());
        Library::open(&new)?;
        assert_eq!(root(), new);
        assert!(Library::open(root())?.books()?.is_empty());
        assert_eq!(Library::open(&old)?.books()?[0].id, book.id);
        Ok(())
    }
}
