//! Offscreen regression test using GPUI's native test renderer and an isolated sample library.
use super::*;
mod reading;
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

// The headless window has no OS move loop. Verify which real mouse
// presses the drag surface consumes and which it leaves to controls.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn check_drag_regions(
    cx: &mut HeadlessAppContext,
    window: WindowHandle<Reader>,
    probes: &[(f32, f32, bool)],
) -> Result<()> {
    for &(x, y, drag) in probes {
        let consumed = cx.update_window(window.into(), |_, w, cx| {
            let position = point(px(x), px(y));
            w.simulate_mouse_move(position, cx);
            let press = w.dispatch_event(
                MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            // Release outside the tested control so the probe doesn't click it.
            let outside = point(px(1.), px(450.));
            w.simulate_mouse_move(outside, cx);
            w.dispatch_event(
                MouseUpEvent {
                    position: outside,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            !press.propagate
        })?;
        ensure!(
            consumed == drag,
            "Unexpected window drag hit at ({x}, {y}), expected {drag}"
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
    #[cfg(feature = "online")]
    if std::env::var_os("RIME_VISUAL_LOGIN").is_some() {
        if let Some(dir) = dest.as_ref() {
            std::fs::create_dir_all(dir)?;
        }
        return check_updates(&mut cx, tmp.path(), dest.as_deref());
    }
    let window = cx.open_window(size(px(1080.), px(760.)), |window, app| {
        app.new(|cx| Reader::new(window, cx, root, Vec::new()))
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
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if name == "shelf" {
            check_drag_regions(
                &mut cx,
                window,
                &[
                    (115., 28., true),
                    (185., 28., false), // sidebar and toggle
                    (275., 32., true),
                    (485., 32., true), // title and free space
                    (865., 32., false),
                    (1013., 32., false), // search and import
                    (860., 7., true),    // space above search
                ],
            )?;
        }
        if name == "shelf-dark" {
            check_book_controls(&mut cx, window, &db, &id, dest.as_deref())?;
        }
    }
    check_updates(&mut cx, tmp.path(), dest.as_deref())?;
    reading::wide(&mut cx, tmp.path(), dest.as_deref())?;
    reading::check(&mut cx, tmp.path(), dest.as_deref())?;
    reading::narrow(&mut cx, tmp.path(), dest.as_deref())?;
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
    let input = std::env::var_os("RIME_CHECK_DOCUMENT").map(PathBuf::from);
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
    let initial = position(cx)?;
    for (mode, delta) in [
        (
            Turn::Horizontal,
            ScrollDelta::Pixels(point(px(-65.), px(1.))),
        ),
        (Turn::Vertical, ScrollDelta::Lines(point(0., -1.))),
    ] {
        command(cx, Action::Tool(Tool::Page(mode)))?;
        scroll(cx, 600., delta)?;
        let next = position(cx)?;
        ensure!(next != initial, "{mode:?} paging did not turn");
        window.read_with(cx, |s, _| {
            let f = s.flow.as_ref().unwrap();
            let h = f.scroll();
            assert_eq!(
                -h.offset().y,
                h.bounds().size.height,
                "page step differs from visible lines"
            );
            assert_eq!(
                f32::from(h.bounds().size.height) % f32::from(f.line_height),
                0.
            );
        })?;
        scroll(cx, 600., delta)?;
        ensure!(position(cx)? == next, "inertia double-turned {mode:?}");
        command(cx, Action::Prev)?;
        ensure!(
            position(cx)? == initial,
            "{mode:?} reverse did not restore position"
        );
    }
    command(cx, Action::Tool(Tool::Page(Turn::Scroll)))?;
    println!("Horizontal, vertical, reverse page turns and wheel inertia OK");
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
    command(cx, Action::FocusMode)?;
    ensure!(
        position(cx)? == last,
        "Entering focus changed a scrolled anchor"
    );
    command(cx, Action::FocusMode)?;
    ensure!(
        position(cx)? == last,
        "Leaving focus changed a scrolled anchor"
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
            include_bytes!("../../ios/Rime/Assets.xcassets/AppIcon.appiconset/AppIcon.png")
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
    let toggle_comic = |cx: &mut HeadlessAppContext, hidden| -> Result<()> {
        cx.update_window(window.into(), |_, w, cx| {
            let position = point(px(580.), px(340.));
            w.simulate_mouse_move(position, cx);
            w.dispatch_event(
                MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.dispatch_event(
                MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })?;
        paint(cx)?;
        ensure!(
            window.read_with(cx, |r, _| r.immersive)? == hidden,
            "Comic controls did not toggle"
        );
        Ok(())
    };
    toggle_comic(cx, true)?;
    scroll(cx, 620., ScrollDelta::Lines(point(0., -1.)))?;
    ensure!(
        window.read_with(cx, |r, _| r.immersive)?,
        "Turning a page restored the controls"
    );
    toggle_comic(cx, false)?;
    ensure!(position(cx)?.part == 1, "Comic wheel did not turn a page");
    command(cx, Action::Prev)?;
    command(cx, Action::Tool(Tool::ComicFit(true)))?;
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

/// Send real pointer and keyboard events through GPUI. These positions are in
/// logical pixels in the fixed 1080 x 760 regression window.
fn check_book_controls(
    cx: &mut HeadlessAppContext,
    window: WindowHandle<Reader>,
    db: &Library,
    id: &str,
    dest: Option<&Path>,
) -> Result<()> {
    let paint = |cx: &mut HeadlessAppContext| -> Result<()> {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                let _ = w.draw(cx);
            })?;
        }
        Ok(())
    };
    let capture = |cx: &mut HeadlessAppContext, name: &str| -> Result<()> {
        if let Some(dir) = dest {
            cx.capture_screenshot(window.into())?
                .save(dir.join(format!("{name}.png")))?;
        }
        Ok(())
    };
    let click = |cx: &mut HeadlessAppContext, x: f32, y: f32, button: MouseButton| -> Result<()> {
        cx.update_window(window.into(), |_, w, cx| {
            let position = point(px(x), px(y));
            w.simulate_mouse_move(position, cx);
            w.dispatch_event(
                MouseDownEvent {
                    position,
                    button,
                    click_count: 1,
                    first_mouse: false,
                    modifiers: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
            w.dispatch_event(
                MouseUpEvent {
                    position,
                    button,
                    click_count: 1,
                    modifiers: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
        })?;
        paint(cx)
    };
    let key = |cx: &mut HeadlessAppContext, text: &'static str| -> Result<()> {
        cx.update_window(window.into(), |_, w, cx| {
            w.dispatch_event(
                KeyDownEvent {
                    keystroke: Keystroke::parse(text).unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                }
                .to_platform_input(),
                cx,
            );
        })?;
        paint(cx)
    };
    let panel = |cx: &HeadlessAppContext| -> Result<&'static str> {
        window.read_with(cx, |s, _| {
            if s.reading.is_some() {
                return "reader";
            }
            match s.popup.as_ref().map(|p| &p.panel) {
                None => "shelf",
                Some(manage::Panel::Menu { .. }) => "menu",
                Some(manage::Panel::Rename) => "rename",
                Some(manage::Panel::Remove) => "remove",
            }
        })
    };
    let name = "《末班渡船》校订本 · 第一卷";
    let original = db.book(id)?;
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_mouse_move(point(px(292.), px(169.)), cx);
    })?;
    paint(cx)?;
    key(cx, "f2")?;
    ensure!(
        panel(cx)? == "rename",
        "F2 over a cover did not start a rename"
    );
    key(cx, "backspace")?;
    key(cx, "enter")?;
    ensure!(panel(cx)? == "rename", "Empty title was accepted");
    window.update(cx, |s, w, cx| {
        s.replace_text_in_range(None, &"灯".repeat(251), w, cx);
    })?;
    key(cx, "enter")?;
    ensure!(panel(cx)? == "rename", "Overlong title was accepted");
    key(cx, "escape")?;
    ensure!(
        db.book(id)?.title == original.title,
        "Cancelled edit was saved"
    );
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_mouse_move(point(px(317.), px(181.)), cx);
    })?;
    paint(cx)?;
    ensure!(
        window.read_with(cx, |s, _| s.hovered.as_deref() == Some(id))?,
        "Cover did not take hover"
    );
    key(cx, "cmd-backspace")?;
    ensure!(
        panel(cx)? == "remove",
        "Delete shortcut missed its confirmation"
    );
    key(cx, "escape")?;
    ensure!(!db.book(id)?.trashed, "Cancelled shortcut removed a book");
    click(cx, 367., 374., MouseButton::Left)?;
    capture(cx, "actions")?;
    ensure!(panel(cx)? == "menu", "More button routed to {}", panel(cx)?);
    click(cx, 422., 459., MouseButton::Left)?;
    capture(cx, "title-edit")?;
    ensure!(panel(cx)? == "rename", "Menu item routed to {}", panel(cx)?);
    window.update(cx, |s, w, cx| {
        s.replace_and_mark_text_in_range(None, "mo", Some(2..2), w, cx);
        s.replace_text_in_range(None, name, w, cx);
    })?;
    paint(cx)?;
    capture(cx, "name")?;
    key(cx, "enter")?;
    ensure!(db.book(id)?.title == name, "Enter did not save the title");
    click(cx, 296., 174., MouseButton::Right)?;
    ensure!(panel(cx)? == "menu", "Right click missed the menu");
    key(cx, "f2")?;
    ensure!(panel(cx)? == "rename", "F2 missed the rename input");
    capture(cx, "rename")?;
    key(cx, "escape")?;
    ensure!(
        panel(cx)? == "shelf" && db.book(id)?.title == name,
        "Escape should cancel"
    );
    click(cx, 367., 374., MouseButton::Left)?;
    ensure!(panel(cx)? == "menu", "Cover menu did not reopen");
    key(cx, "delete")?;
    capture(cx, "delete")?;
    ensure!(
        panel(cx)? == "remove" && !db.book(id)?.trashed,
        "Must confirm removal"
    );
    key(cx, "escape")?;
    ensure!(!db.book(id)?.trashed, "Cancel changed the library");
    click(cx, 92., 359., MouseButton::Right)?;
    ensure!(panel(cx)? == "menu", "Recent entry has no context menu");
    key(cx, "delete")?;
    key(cx, "enter")?;
    ensure!(
        db.book(id)?.trashed && db.books()?.len() == 2,
        "Removal failed"
    );
    capture(cx, "removed")?;
    click(cx, 578., 718., MouseButton::Left)?;
    ensure!(!db.book(id)?.trashed, "Undo did not restore the book");
    click(cx, 307., 177., MouseButton::Right)?;
    key(cx, "delete")?;
    click(cx, 675., 446., MouseButton::Left)?;
    ensure!(
        db.book(id)?.trashed,
        "Explicit trash confirmation did not work"
    );
    click(cx, 103., 269., MouseButton::Left)?;
    capture(cx, "trash")?;
    ensure!(
        window.read_with(cx, |s, _| s.filter == 4)?,
        "Bin was not opened"
    );
    click(cx, 1008., 198., MouseButton::Left)?;
    ensure!(!db.book(id)?.trashed, "Restore button missed");
    click(cx, 1029., 90., MouseButton::Left)?;
    capture(cx, "list")?;
    click(cx, 1029., 167., MouseButton::Left)?;
    ensure!(panel(cx)? == "menu", "List action missed the menu");
    key(cx, "enter")?;
    capture(cx, "rename-list")?;
    ensure!(panel(cx)? == "rename", "List rename failed");
    click(cx, 397., 418., MouseButton::Left)?;
    paint(cx)?;
    click(cx, 712., 461., MouseButton::Left)?;
    let restored = db.book(id)?;
    ensure!(
        restored.title == original.title
            && restored.position == original.position
            && restored.mark_count == original.mark_count,
        "Shelf action changed the original identity or position"
    );
    window.update(cx, |s, w, cx| s.perform(Action::List(false), w, cx))?;
    paint(cx)?;
    println!("GPUI: more button, right click, IME, rename, cancel, trash and restore verified");
    Ok(())
}

// Use real hit-testing for the modal backdrop and the controls that sit above
// it. Normal UI tests are offline. A public release is optional for screenshots.
fn check_updates(cx: &mut HeadlessAppContext, tmp: &Path, dest: Option<&Path>) -> Result<()> {
    use rime_core::updates as feed;
    use updates::Phase;
    let version = if std::env::var_os("RIME_VISUAL_UPDATE").is_some() {
        feed::check("v0.1.3-preview.1", true, feed::Target::desktop().unwrap())?
    } else {
        None
    };
    for (width, height, name) in [(1080., 760., "updates"), (320., 360., "narrow-updates")] {
        let root = tmp.join(name);
        let window = cx.open_window(size(px(width), px(height)), |w, app| {
            app.new(|cx| {
                let mut r = Reader::new(w, cx, root, Vec::new());
                r.appearance.night = width < 500.;
                r
            })
        })?;
        let paint = |cx: &mut HeadlessAppContext| -> Result<()> {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update_window(window.into(), |_, w, cx| {
                    let _ = w.draw(cx);
                })?;
            }
            Ok(())
        };
        let click =
            |cx: &mut HeadlessAppContext, x: f32, y: f32, button: MouseButton| -> Result<()> {
                cx.update_window(window.into(), |_, w, cx| {
                    let position = point(px(x), px(y));
                    w.simulate_mouse_move(position, cx);
                    w.dispatch_event(
                        MouseDownEvent {
                            position,
                            button,
                            click_count: 1,
                            first_mouse: false,
                            modifiers: Default::default(),
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        MouseUpEvent {
                            position,
                            button,
                            click_count: 1,
                            modifiers: Default::default(),
                        }
                        .to_platform_input(),
                        cx,
                    );
                })?;
                paint(cx)
            };
        let key = |cx: &mut HeadlessAppContext, text: &'static str| -> Result<()> {
            cx.update_window(window.into(), |_, w, cx| {
                w.dispatch_event(
                    KeyDownEvent {
                        keystroke: Keystroke::parse(text).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }
                    .to_platform_input(),
                    cx,
                );
            })?;
            paint(cx)
        };

        paint(cx)?;
        #[cfg(feature = "online")]
        {
            if width > 500. {
                click(cx, 59., 730., MouseButton::Left)?;
            } else {
                window.update(cx, |s, w, cx| {
                    s.perform(Action::Reign(sync::Command::Open), w, cx)
                })?;
                paint(cx)?;
            }
            window.read_with(cx, |r, _| {
                assert!(r.sync.shown && r.sync.account.is_none() && r.sync.config.is_none());
                assert!(r.sync.field(sync::Field::Server).value.is_empty() && !r.sync.remembered);
            })?;
            if let Some(dir) = dest {
                cx.capture_screenshot(window.into())?
                    .save(dir.join(format!("reign-{name}.png")))?;
            }
            key(cx, "tab")?;
            window.read_with(cx, |s, _| assert!(s.sync.entry == sync::Field::Pin))?;
            key(cx, "shift-tab")?;
            window.read_with(cx, |s, _| assert!(s.sync.entry == sync::Field::Server))?;
            window.update(cx, |s, w, cx| {
                s.sync.input().value = "http://insecure.example".to_owned();
                s.sync.input().move_to_end();
                s.perform(Action::Reign(sync::Command::Login), w, cx);
                assert!(s.sync.login.is_none() && !s.sync.error.is_empty());
            })?;
            if std::env::var_os("RIME_VISUAL_LOGIN").is_some() {
                let command = |cx: &mut HeadlessAppContext, cmd| -> Result<()> {
                    window.update(cx, |s, w, cx| s.perform(Action::Reign(cmd), w, cx))?;
                    paint(cx)
                };
                let input = |cx: &mut HeadlessAppContext, text: &str| -> Result<()> {
                    window.update(cx, |s, w, cx| {
                        s.sync.input().select_all();
                        s.replace_text_in_range(None, text, w, cx);
                    })?;
                    paint(cx)
                };
                input(cx, &std::env::var("RIME_TEST_ROUTE")?)?;
                command(cx, sync::Command::Probe)?;
                let pin = std::env::var("RIME_TEST_PIN")?;
                window.read_with(cx, |s, _| {
                    assert!(
                        s.sync.entry == sync::Field::Pin
                            && s.sync.fingerprint.as_ref().unwrap().1 == pin
                    );
                    assert!(
                        s.sync.field(sync::Field::Pin).value.is_empty(),
                        "A probe must never self-approve"
                    );
                })?;
                if width > 500. {
                    input(cx, &pin)?;
                } else {
                    key(cx, "shift-tab")?;
                    let link = format!("{}#sha256={pin}", std::env::var("RIME_TEST_ROUTE")?);
                    input(cx, &link)?;
                    command(cx, sync::Command::Login)?;
                    window.read_with(cx, |s, _| {
                        assert!(s.sync.review.is_some() && s.sync.login.is_none());
                        assert_eq!(s.sync.review.as_ref().unwrap().fingerprint, pin);
                    })?;
                    if let Some(dir) = dest {
                        cx.capture_screenshot(window.into())?
                            .save(dir.join(format!("review-{name}.png")))?;
                    }
                }
                command(cx, sync::Command::Login)?;
                window.read_with(cx, |s, _| {
                    assert!(s.sync.login.is_some() && s.sync.entry == sync::Field::Username)
                })?;
                if let Some(dir) = dest {
                    cx.capture_screenshot(window.into())?
                        .save(dir.join(format!("consent-{name}.png")))?;
                }
                input(cx, "admin")?;
                key(cx, "tab")?;
                input(cx, "排版测试")?;
                key(cx, "ctrl-a")?;
                key(cx, "ctrl-c")?;
                window.read_with(cx, |s, app| {
                    assert!(s.sync.entry == sync::Field::Password);
                    assert_eq!(s.sync.field(sync::Field::Password).display(), "••••");
                    assert_ne!(
                        app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                        Some("排版测试")
                    );
                })?;
                input(cx, &std::env::var("RIME_TEST_ADMIN")?)?;
                command(cx, sync::Command::Submit)?;
                window.read_with(cx, |s, _| {
                    assert!(
                        s.sync.account.is_some() && !s.sync.remembered && s.sync.config.is_none(),
                        "login failed: {}",
                        s.sync.error
                    );
                    assert!(s.sync.field(sync::Field::Password).value.is_empty());
                })?;
                if let Some(dir) = dest {
                    cx.capture_screenshot(window.into())?
                        .save(dir.join(format!("logged-in-{name}.png")))?;
                }
                command(cx, sync::Command::Logout)?;
                println!(
                    "Native Route consent, password masking, login without sync and logout OK ({width})"
                );
            } else {
                key(cx, "escape")?;
            }
            window.read_with(cx, |s, _| assert!(!s.account_open()))?;
        }
        if width > 500. {
            click(cx, 147., 28., MouseButton::Left)?;
        } else {
            key(cx, "ctrl-shift-u")?;
        }
        window.read_with(cx, |s, _| {
            assert!(
                s.updates.shown,
                "update settings did not open at width {width}"
            );
            assert_eq!(s.updates.phase, Phase::Current);
        })?;
        if let Some(dir) = dest {
            cx.capture_screenshot(window.into())?
                .save(dir.join(format!("{name}.png")))?;
        }
        if width > 500. {
            click(cx, 540., 380., MouseButton::Left)?;
            window.read_with(cx, |s, _| {
                assert!(s.updates.shown, "a click inside the update card closed it");
                assert!(
                    s.updates.prefs.background,
                    "the download switch did not receive the click"
                );
            })?;
            click(cx, 20., 100., MouseButton::Left)?;
            window.read_with(cx, |s, _| assert!(!s.updates.shown))?;
            key(cx, "ctrl-shift-u")?;
        }
        if let Some(update) = &version {
            for (phase, suffix) in [(Phase::Available, "offer"), (Phase::Ready, "restart")] {
                window.update(cx, |s, _, cx| {
                    s.updates.candidate = Some(update.clone());
                    s.updates.phase = phase;
                    s.updates.prefs.background = false;
                    cx.notify();
                })?;
                paint(cx)?;
                if let Some(dir) = dest {
                    cx.capture_screenshot(window.into())?
                        .save(dir.join(format!("{name}-{suffix}.png")))?;
                }
            }
        }
        key(cx, "escape")?;
        window.read_with(cx, |s, _| assert!(!s.updates.shown))?;
        println!("{name}: update controls OK");
    }
    Ok(())
}
