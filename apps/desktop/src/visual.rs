//! Offscreen regression test using GPUI's native test renderer and an isolated sample library.
use super::*;
use image::RgbaImage;

const FIXTURES: [(&str, &str); 3] = [
    (
        "末班渡船",
        include_str!("../../../tests/fixtures/last-ferry.txt"),
    ),
    (
        "风过芦原",
        include_str!("../../../tests/fixtures/reeds.txt"),
    ),
    (
        "山线来信",
        include_str!("../../../tests/fixtures/mountain-line.txt"),
    ),
];

fn check_gradient(image: &RgbaImage, edge: u32) -> Result<()> {
    // The interior margins are outside controls, covers, text and the active row.
    let x_scale = image.width() as f32 / 1080.;
    let y_scale = image.height() as f32 / 760.;
    let pixel = |x: u32, y: u32| {
        image
            .get_pixel((x as f32 * x_scale) as u32, (y as f32 * y_scale) as u32)
            .0
    };
    let delta = |a: [u8; 4], b: [u8; 4]| (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
    let paper = pixel(edge + 8, 505);
    ensure!(delta(pixel(4, 505), paper) > 5, "sidebar tint is missing");
    ensure!(
        delta(pixel(4, 18), pixel(4, 660)) > 5,
        "vertical gradient is missing"
    );
    for y in [53, 270, 505, 620] {
        ensure!(
            delta(pixel(edge - 1, y), pixel(edge + 1, y)) <= 2,
            "visible seam at y={y}"
        );
    }
    Ok(())
}

pub(super) fn run(dest: Option<PathBuf>) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("isolated");
    let mut db = Library::open(&root)?;
    let mut id = String::new();
    for (i, (title, text)) in FIXTURES.iter().enumerate().rev() {
        let file = tmp.path().join(format!("{title}.txt"));
        std::fs::write(&file, text)?;
        let b = db.import(file)?;
        if i == 0 {
            id = b.id;
        }
    }
    let anchor = Location { part: 1, offset: 0 };
    let page = db.page(&id, anchor, Layout::default())?;
    db.displayed(&id, anchor, &page, true)?;
    db.toggle_mark(&id, anchor, "船到河心，岸边的房子都只剩下屋顶的一条细线。")?;
    let platform = gpui_platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let window = cx.open_window(size(px(1080.), px(760.)), |window, app| {
        app.new(|cx| {
            let mut reader = Reader::new(window, cx, root, Vec::new());
            // Ignore any real account configured by the person running the tests.
            reader.sync.config = None;
            reader
        })
    })?;
    for (name, actions, edge) in [
        ("shelf", vec![], 214),
        ("shelf-dark", vec![Action::Night], 214),
        (
            "contents-dark",
            vec![Action::Open(id.clone()), Action::Panel],
            240,
        ),
        ("contents", vec![Action::Night], 240),
        ("empty", vec![Action::Home], 214),
    ] {
        for action in actions {
            cx.run_until_parked();
            window.update(&mut cx, |s, w, cx| s.perform(action, w, cx))?;
        }
        if name == "empty" {
            cx.run_until_parked();
            window.update(&mut cx, |s, _, cx| {
                s.books.clear();
                cx.notify();
            })?;
        }
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                let _ = w.draw(cx);
            })?;
        }
        window.read_with(&cx, |r, _| {
            assert_eq!(r.books.len(), if name == "empty" { 0 } else { 3 });
            assert_eq!(appearance::Appearance::load(&r.root), r.appearance);
            assert!(r.notice.is_empty(), "{}", r.notice);
            if edge == 240 {
                assert!(r.panel);
                let reading = r.reading.as_ref().unwrap();
                assert_eq!(reading.page.position, anchor);
                assert_eq!(reading.marks.len(), 1);
            }
        })?;
        let image = cx.capture_screenshot(window.into())?;
        if let Some(dir) = &dest {
            std::fs::create_dir_all(dir)?;
            image.save(dir.join(format!("{name}.png")))?;
        }
        check_gradient(&image, edge)?;
        println!("{name}: {}x{} gradient OK", image.width(), image.height());
    }
    check_scrolling(&mut cx, window, &mut db, tmp.path(), dest.as_deref())
}

/// Exercise native hit testing as well as application actions. An optional
/// external file is used only in this throwaway library, never copied to docs.
fn check_scrolling(
    cx: &mut HeadlessAppContext,
    window: WindowHandle<Reader>,
    db: &mut Library,
    tmp: &Path,
    dest: Option<&Path>,
) -> Result<()> {
    let input = std::env::var_os("RREAD_CHECK_DOCUMENT").map(PathBuf::from);
    let external = input.is_some();
    let file = input.unwrap_or_else(|| tmp.join("滚动回归.txt"));
    if !external {
        let mut text = String::new();
        for chapter in 1..=64 {
            text.push_str(&format!("第{chapter}章 旅行\n"));
            for line in 1..=37 {
                text.push_str(&format!("第{line}行🌙。路灯照亮归途，风吹过很远的桥。海上还有一盏微小的灯，抬头是星星。\n"));
            }
        }
        std::fs::write(&file, text)?;
    }
    let book = db.import(&file)?;
    ensure!(
        !book.comic() && book.parts > 9,
        "A long text document is needed for this smoke test"
    );
    let paint = |cx: &mut HeadlessAppContext| -> Result<()> {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                let _ = w.draw(cx);
            })?;
        }
        Ok(())
    };
    let command = |cx: &mut HeadlessAppContext, action| -> Result<()> {
        window.update(cx, |r, w, cx| r.perform(action, w, cx))?;
        paint(cx)
    };
    let position = |cx: &HeadlessAppContext| -> Result<Location> {
        window.read_with(cx, |r, _| {
            assert!(r.notice.is_empty(), "{}", r.notice);
            r.reading.as_ref().unwrap().page.position
        })
    };
    let scroll = |cx: &mut HeadlessAppContext, x: f32, delta: ScrollDelta| -> Result<()> {
        cx.update_window(window.into(), |_, w, cx| {
            let position = point(px(x), px(380.));
            w.simulate_mouse_move(position, cx);
            w.dispatch_event(
                ScrollEvent {
                    position,
                    delta,
                    touch_phase: TouchPhase::Moved,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })?;
        paint(cx)
    };
    command(cx, Action::Open(book.id.clone()))?;
    command(cx, Action::Panel)?;
    let start = position(cx)?;
    let count = window.read_with(cx, |r, _| {
        let toc = &r.reading.as_ref().unwrap().toc;
        (toc.start(), toc.front, toc.items.len() - toc.front)
    })?;
    ensure!(
        count.0 == start.part && start.offset == 0,
        "Unexpected book start {start:?} {count:?}"
    );
    println!(
        "Reading starts at part {}, {} front entries, {} chapters",
        start.part, count.1, count.2
    );
    if let Some(dir) = dest {
        cx.capture_screenshot(window.into())?
            .save(dir.join("scroll-start.png"))?;
    }
    scroll(cx, 600., ScrollDelta::Pixels(point(px(0.), px(-174.))))?;
    let down = position(cx)?;
    ensure!(
        down.part == start.part && down.offset > 0,
        "Touchpad did not move the text: {start:?} -> {down:?}"
    );
    scroll(cx, 600., ScrollDelta::Lines(point(0., -4.)))?;
    let wheel = position(cx)?;
    ensure!(
        wheel.offset > down.offset,
        "Mouse wheel did not move: {down:?} -> {wheel:?}"
    );
    scroll(cx, 600., ScrollDelta::Pixels(point(px(0.), px(130.))))?;
    let up = position(cx)?;
    ensure!(up.offset < wheel.offset, "Upward gesture was ignored");
    scroll(cx, 100., ScrollDelta::Pixels(point(px(0.), px(-520.))))?;
    ensure!(position(cx)? == up, "Outline scroll affected the book");
    window.read_with(cx, |r, _| {
        assert!(r.toc_scroll.0.borrow().base_handle.offset().y < px(0.))
    })?;
    command(cx, Action::Size(2))?;
    ensure!(
        position(cx)? == up,
        "Font change shifted the reading anchor"
    );
    command(cx, Action::Panel)?;
    ensure!(
        position(cx)? == up,
        "Closing the outline shifted the reading anchor"
    );
    command(cx, Action::Next)?;
    ensure!(
        position(cx)?.offset > up.offset,
        "Keyboard paging stopped working"
    );
    command(cx, Action::Jump(start))?;
    let mut last = position(cx)?;
    for _ in 0..170 {
        scroll(cx, 615., ScrollDelta::Pixels(point(px(0.), px(-680.))))?;
        let at = position(cx)?;
        ensure!(
            (at.part, at.offset) > (last.part, last.offset),
            "Continuous scrolling stalled or reversed: {last:?} -> {at:?}"
        );
        last = at;
        if last.part >= start.part + 6 {
            break;
        }
    }
    ensure!(
        last.part >= start.part + 6,
        "Could not cross the initial prefetch boundary"
    );
    command(cx, Action::Mark)?;
    ensure!(
        db.marks(&book.id)?[0].position == last,
        "Bookmark not at visible line"
    );
    if let Some(dir) = dest {
        cx.capture_screenshot(window.into())?
            .save(dir.join("scroll-middle.png"))?;
    }
    scroll(cx, 610., ScrollDelta::Pixels(point(px(0.), px(-104.))))?;
    let resume = position(cx)?;
    command(cx, Action::Home)?;
    ensure!(
        db.book(&book.id)?.position == resume,
        "Leaving immediately lost the latest scroll"
    );
    command(cx, Action::Open(book.id.clone()))?;
    ensure!(
        position(cx)? == resume,
        "Reopening failed to restore the displayed text"
    );
    command(cx, Action::Jump(last))?;
    ensure!(position(cx)? == last, "Bookmark navigation failed");
    for _ in 0..170 {
        scroll(cx, 625., ScrollDelta::Pixels(point(px(0.), px(610.))))?;
        let at = position(cx)?;
        ensure!(
            (at.part, at.offset) < (last.part, last.offset),
            "Reverse scroll stalled: {last:?} -> {at:?}"
        );
        last = at;
        if last.part <= start.part + 1 {
            break;
        }
    }
    ensure!(
        last.part <= start.part + 1,
        "Could not scroll back through the reloaded range"
    );
    command(cx, Action::Home)?;
    // Even a screen taller than a handful of tiny chapters must keep moving.
    let short = tmp.join("极短章节.txt");
    std::fs::write(
        &short,
        (1..=360)
            .map(|i| format!("第{i}章 字\n光。\n"))
            .collect::<String>(),
    )?;
    let short_book = db.import(short)?;
    command(cx, Action::Open(short_book.id))?;
    for _ in 0..10 {
        scroll(cx, 600., ScrollDelta::Pixels(point(px(0.), px(-610.))))?;
    }
    ensure!(
        position(cx)?.part >= 30,
        "Short sections stopped scrolling at {:?}",
        position(cx)?
    );
    let final_chapter = Location {
        part: short_book.parts - 1,
        offset: 0,
    };
    command(cx, Action::Jump(final_chapter))?;
    ensure!(
        position(cx)? == final_chapter,
        "Jumping to the last short chapter changed the anchor to {:?}",
        position(cx)?
    );
    command(cx, Action::Home)?;
    // Use original artwork, independent of the user's documents, for two
    // different geometries. The first image is taller than the viewport at fit-width.
    let comic_path = tmp.join("翻页.cbz");
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&comic_path)?);
    for (name, bytes) in [
        (
            "1.png",
            include_bytes!("../../ios/rRead/Assets.xcassets/AppIcon.appiconset/AppIcon.png")
                .as_slice(),
        ),
        (
            "2.png",
            include_bytes!("../assets/landscapes.png").as_slice(),
        ),
    ] {
        archive.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )?;
        std::io::Write::write_all(&mut archive, bytes)?;
    }
    archive.finish()?;
    let comic = db.import(&comic_path)?;
    command(cx, Action::Open(comic.id))?;
    scroll(cx, 620., ScrollDelta::Lines(point(0., -1.)))?;
    ensure!(position(cx)?.part == 1, "Comic wheel did not turn a page");
    command(cx, Action::Prev)?;
    command(cx, Action::Fit)?;
    window.update(cx, |s, _, _| {
        s.last_wheel_turn = None;
    })?;
    scroll(cx, 620., ScrollDelta::Pixels(point(px(0.), px(-129.))))?;
    window.read_with(cx, |s, _| {
        let handle = &s.comic_strip;
        assert!(
            handle.offset().y < px(0.),
            "Image did not scroll: {:?}, max {:?}",
            handle.offset(),
            handle.max_offset()
        );
    })?;
    ensure!(position(cx)?.part == 0, "Image turned before the bottom");
    for _ in 0..10 {
        scroll(cx, 620., ScrollDelta::Lines(point(0., -8.)))?;
        if position(cx)?.part == 1 {
            break;
        }
    }
    ensure!(
        position(cx)?.part == 1,
        "Wheel did not advance after the bottom edge"
    );
    command(cx, Action::Home)?;
    println!("Comic wheel, fit-width image and bottom edge passed");
    println!(
        "Native wheel and touchpad, independent outline, reflow, keyboard, forward/back chapter changes, mark and reopen OK"
    );
    Ok(())
}
