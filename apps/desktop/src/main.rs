use anyhow::{Context as _, Result, ensure};
use gpui::{prelude::*, *};
use gpui_platform::application;
use rread_core::{Book, Bookmark, Layout, Library, Location, Page};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

mod sync;
mod ui;

struct Reading {
    book: Book,
    page: Page,
    marks: Vec<Bookmark>,
    toc: Vec<(u32, String)>,
    image: Option<Arc<RenderImage>>,
    layout: Layout,
}
#[derive(Clone)]
enum Action {
    Pick,
    Open(String),
    Home,
    Prev,
    Next,
    Jump(Location),
    Mark,
    Panel,
    Night,
    Size(i32),
    Filter(u8),
    Resolve(bool),
    Demo,
    Sync,
    Accept,
    Cancel,
}

struct Reader {
    sync: sync::Connection,
    root: PathBuf,
    focus: FocusHandle,
    books: Vec<Book>,
    reading: Option<Reading>,
    busy: bool,
    panel: bool,
    filter: u8,
    night: bool,
    font: i32,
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
            sync: sync::Connection::new(),
            root,
            focus,
            books: vec![],
            reading: None,
            busy: false,
            panel: false,
            filter: 0,
            night: false,
            font: 21,
            notice: String::new(),
            stale: vec![],
        };
        r.library(paths, cx);
        r
    }
    fn library(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.job(
            cx,
            move || {
                let mut lib = Library::open(root)?;
                let mut errors = vec![];
                for path in paths {
                    if let Err(e) = lib.import(&path) {
                        errors.push(format!(
                            "{} · {e:#}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                }
                Ok((lib.books()?, errors.join("    ")))
            },
            |s, (books, err)| {
                s.books = books;
                s.notice = err;
                s.close();
                s.filter = 0;
            },
        );
    }
    fn close(&mut self) {
        if let Some(mut old) = self.reading.take() {
            if let Some(img) = old.image.take() {
                self.stale.push(img);
            }
        }
        self.panel = false;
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
        cx.notify();
        let task = cx.background_spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, move |s, cx| {
                s.busy = false;
                match result {
                    Ok(value) => {
                        done(s, value);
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
    fn layout(&self, window: &Window) -> Layout {
        let sz = window.viewport_size();
        let width =
            (f32::from(sz.width) - 116. - if self.panel { 240. } else { 0. }).clamp(120., 780.);
        Layout {
            columns: (width / (self.font as f32 * 0.56)).floor() as usize,
            rows: ((f32::from(sz.height) - 242.) / (self.font as f32 * 1.85)).max(2.) as usize,
        }
    }
    fn load(&mut self, id: String, at: Option<Location>, window: &Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let layout = self.layout(window);
        let width = (f32::from(window.viewport_size().width) * window.scale_factor())
            .clamp(640., 3200.) as u32;
        self.job(
            cx,
            move || {
                let lib = Library::open(root)?;
                let mut book = lib.book(&id)?;
                let page = lib.page(&id, at.unwrap_or(book.position), layout)?;
                let image = page
                    .image
                    .as_deref()
                    .map(|p| decode(p, width))
                    .transpose()?;
                if let Some(pos) = at {
                    lib.save(&id, pos)?;
                    book = lib.book(&id)?;
                }
                let marks = lib.marks(&id)?;
                let toc = lib.contents(&id)?;
                Ok(Reading {
                    book,
                    page,
                    marks,
                    toc,
                    image,
                    layout,
                })
            },
            |s, reading| {
                if let Some(mut old) = s.reading.replace(reading) {
                    if let Some(img) = old.image.take() {
                        s.stale.push(img);
                    }
                }
            },
        );
    }
    fn perform(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let root = self.root.clone();
        if matches!(action, Action::Mark) {
            self.schedule(cx);
        }
        match action {
            Action::Sync => self.connect(cx),
            Action::Cancel => self.sync.pending = None,
            Action::Accept => {
                self.sync.config = self.sync.pending.take();
                self.synchronize(cx);
            }
            Action::Home => self.library(vec![], cx),
            Action::Open(id) => self.load(id, None, window, cx),
            Action::Filter(n) => self.filter = n,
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
            Action::Demo => {
                self.job(
                    cx,
                    move || {
                        let dir = tempfile::tempdir()?;
                        let src = dir.path().join("末班渡船.txt");
                        std::fs::write(&src, include_str!("../../../examples/last-ferry.txt"))?;
                        let mut lib = Library::open(root)?;
                        lib.import(&src)?;
                        lib.books()
                    },
                    |s, books| {
                        s.books = books;
                        s.filter = 0;
                    },
                );
            }
            Action::Night => self.night = !self.night,
            Action::Size(delta) => self.font = (self.font + delta).clamp(15, 35),
            Action::Panel => self.panel = !self.panel,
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
                                l.books()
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
                            self.load(id, Some(at), window, cx);
                        }
                    }
                }
            }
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

fn main() -> Result<()> {
    let root = std::env::var_os("RREAD_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            directories::ProjectDirs::from("io", "AyasukaRan", "rRead")
                .map(|d| d.data_local_dir().to_path_buf())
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
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(680.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("rRead".into()),
                    ..Default::default()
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
