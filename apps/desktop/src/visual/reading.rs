//! Real pointer and key dispatch across reader widths in isolated test libraries.
use super::*;

fn repaint(window: WindowHandle<Reader>, cx: &mut HeadlessAppContext) -> Result<()> {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, w, cx| {
            let _ = w.draw(cx);
        })?;
    }
    Ok(())
}

fn gesture(
    window: WindowHandle<Reader>,
    cx: &mut HeadlessAppContext,
    from: Point<Pixels>,
    to: Point<Pixels>,
    button: MouseButton,
    count: usize,
) -> Result<()> {
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_mouse_move(from, cx);
        w.dispatch_event(
            MouseDownEvent {
                position: from,
                button,
                click_count: count,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    })?;
    if to != from {
        repaint(window, cx)?;
        cx.update_window(window.into(), |_, w, cx| {
            w.dispatch_event(
                MouseMoveEvent {
                    position: to,
                    pressed_button: Some(button),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })?;
        repaint(window, cx)?;
        window.read_with(cx, |r, _| {
            assert!(
                r.flow.as_ref().unwrap().selected().is_some(),
                "Drag did not highlight until release"
            )
        })?;
    }
    cx.update_window(window.into(), |_, w, cx| {
        w.dispatch_event(
            MouseUpEvent {
                position: to,
                button,
                click_count: count,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    })?;
    repaint(window, cx)
}

/// A 1444 px wide window with the desktop reader's 15 px, 1.5 line spacing settings.
pub(super) fn wide(cx: &mut HeadlessAppContext, tmp: &Path, dest: Option<&Path>) -> Result<()> {
    let root = tmp.join("wide-library");
    let path = tmp.join("末班渡船.txt");
    // Join adjacent sentences in our fixture to exercise the far edge of long lines.
    let story = FIXTURES[0]
        .1
        .replace("关掉。\n　　先是", "关掉。先是")
        .replace("东西。\n　　每把", "东西。每把")
        .replace("上了岸。\n　　那个", "上了岸。那个");
    std::fs::write(&path, &story)?;
    let book = Library::open(&root)?.import(&path)?;
    let window = cx.open_window(size(px(1444.), px(760.)), |w, app| {
        app.new(|cx| {
            let mut r = Reader::new(w, cx, root, Vec::new());
            r.appearance.font = 15;
            r.appearance.spacing = 1.5;
            r.appearance.night = true;
            r
        })
    })?;
    let paint = |cx: &mut HeadlessAppContext| repaint(window, cx);
    let capture = |cx: &mut HeadlessAppContext, name: &str| -> Result<()> {
        if let Some(dir) = dest {
            cx.capture_screenshot(window.into())?
                .save(dir.join(format!("wide-{name}.png")))?;
        }
        Ok(())
    };
    let command = |cx: &mut HeadlessAppContext, action| -> Result<()> {
        window.update(cx, |r, w, cx| r.perform(action, w, cx))?;
        paint(cx)
    };
    let check = |cx: &HeadlessAppContext, viewport: f32, inset: f32| -> Result<()> {
        window.read_with(cx, |r, _| {
            let flow = r.flow.as_ref().unwrap();
            let bounds = flow.scroll().bounds();
            assert_eq!(bounds.size.width, px(viewport));
            assert_eq!(flow.width, px(viewport - 2. * inset));
            assert_eq!(
                r.reading.as_ref().unwrap().page.position,
                Location::default()
            );
        })
    };
    let resize = |cx: &mut HeadlessAppContext, width: f32| -> Result<()> {
        // Deliver the native resize callback after changing the headless frame.
        let scale = cx.update_window(window.into(), |_, w, _| {
            w.resize(size(px(width), px(760.)));
            w.scale_factor()
        })?;
        cx.simulate_window_scale_factor_change(window.into(), scale);
        paint(cx)
    };
    paint(cx)?;
    command(cx, Action::Open(book.id.clone()))?;
    check(cx, 1444., 56.)?;
    capture(cx, "night")?;
    // Use the last four glyphs of a line that extends beyond the old right edge.
    let (start, end, expected) = window.update(cx, |r, w, _| {
        let f = r.flow.as_ref().unwrap();
        let (i, line) = f
            .rows
            .iter()
            .enumerate()
            .find(|(_, l)| l.text.contains("渡船要开了"))
            .unwrap();
        let mut run = w.text_style().to_run(line.text.len());
        run.font = f.font.clone();
        let shape =
            w.text_system()
                .layout_line(line.text.clone(), line.font_size(15), &[run], None);
        let byte = line.text.char_indices().rev().nth(3).unwrap().0;
        let bounds = f.scroll().bounds();
        let y = bounds.top() + f.line_height * (i as f32 + 0.5);
        let x = bounds.center().x - f.width * 0.5 + line.indent;
        let a = point(x + shape.x_for_index(byte) + px(1.), y);
        let b = point(x + shape.width + px(1.), y);
        (a, b, line.text[byte..].to_string())
    })?;
    ensure!(
        start.x > px(1200.) && end.x < px(1400.),
        "Wide line did not reach the right edge: {start:?} {end:?}"
    );
    gesture(window, cx, start, end, MouseButton::Left, 1)?;
    let copy = |cx: &mut HeadlessAppContext| -> Result<String> {
        window.read_with(cx, |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(String::new()))
        })?;
        command(cx, Action::CopyText)?;
        window.read_with(cx, |_, cx| {
            cx.read_from_clipboard()
                .and_then(|i| i.text())
                .unwrap_or_default()
        })
    };
    ensure!(copy(cx)? == expected, "Right-edge selection mismatch");
    command(cx, Action::Panel)?;
    check(cx, 1204., 56.)?;
    ensure!(
        copy(cx)? == expected,
        "Docking the contents lost the selection"
    );
    command(cx, Action::Panel)?;
    resize(cx, 640.)?;
    check(cx, 640., 38.)?;
    ensure!(
        copy(cx)? == expected,
        "Narrowing the window lost the selection"
    );
    resize(cx, 1444.)?;
    ensure!(
        copy(cx)? == expected,
        "Widening the window lost the selection"
    );
    command(cx, Action::ClearSelection)?;
    command(cx, Action::Night)?;
    command(cx, Action::Size(6))?;
    command(cx, Action::Tool(Tool::Spacing(0.3)))?;
    capture(cx, "day")?;
    let button = window.read_with(cx, |r, _| r.tools.format_bounds.get().center())?;
    gesture(window, cx, button, button, MouseButton::Left, 1)?;
    capture(cx, "format")?;
    // Click the increment and Auto controls in the popover above Aa.
    let margin_y = px(760. - ui::FOOTER_HEIGHT - 254.);
    let plus = point(button.x + px(140.), margin_y);
    let auto = point(button.x - px(74.), margin_y);
    gesture(window, cx, plus, plus, MouseButton::Left, 1)?;
    check(cx, 1444., 64.)?;
    gesture(window, cx, auto, auto, MouseButton::Left, 1)?;
    check(cx, 1444., 56.)?;
    command(cx, Action::Tool(Tool::Close))?;
    window.read_with(cx, |r, _| {
        assert_eq!(r.appearance.margin, None);
        assert_eq!(r.appearance.font, 21);
        assert_eq!(r.appearance.spacing, 1.8);
        assert_eq!(appearance::Appearance::load(&r.root), r.appearance);
    })?;
    command(cx, Action::Line(2))?;
    let anchor = |cx: &HeadlessAppContext| {
        window.read_with(cx, |r, _| r.reading.as_ref().unwrap().page.position)
    };
    let before = anchor(cx)?;
    ensure!(before.offset > 0, "Reading must have moved into the text");
    for width in [640., 320., 720., 1444.] {
        resize(cx, width)?;
        ensure!(
            anchor(cx)? == before,
            "Reflow changed the reading position at {width}"
        );
    }
    println!("1444 px reader, far-edge selection, docked drawer, margin reset and resize OK");
    Ok(())
}

pub(super) fn check(cx: &mut HeadlessAppContext, tmp: &Path, dest: Option<&Path>) -> Result<()> {
    let root = tmp.join("selection-library");
    let mut library = Library::open(&root)?;
    let path = tmp.join("末班渡船 · 试读.epub");
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&path)?);
    let (first, rest) = FIXTURES[0].1.split_once("第二章").unwrap();
    let (second, third) = rest.split_once("第三章").unwrap();
    let first = first.trim_end().replace("修表铺", "修表铺🕰️");
    let chapter = |body: &str| {
        let mut lines = body.lines();
        let heading = lines.next().unwrap().trim();
        let text = lines.map(|s| format!("<p>{s}</p>")).collect::<String>();
        format!("<html><body><h1>{heading}</h1>{text}</body></html>")
    };
    for (name, data) in [
        ("META-INF/container.xml", r#"<container><rootfile full-path="book.opf"/></container>"#.into()),
        ("book.opf", r#"<package><manifest><item id="a" href="a.xhtml"/><item id="b" href="b.xhtml"/><item id="c" href="c.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/><itemref idref="c"/></spine></package>"#.into()),
        ("a.xhtml", chapter(&first)),
        ("b.xhtml", chapter(&format!("第二章{second}"))),
        ("c.xhtml", chapter(&format!("第三章{third}"))),
    ] {
        archive.start_file(name, zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored))?;
        std::io::Write::write_all(&mut archive, data.as_bytes())?;
    }
    archive.finish()?;
    let book = library.import(&path)?;
    let expected = library.text_window(&book.id, 0..2)?;
    let body = &expected[0].1;
    let paragraph = body.lines().nth(2).unwrap();
    let window = cx.open_window(size(px(720.), px(760.)), |w, app| {
        app.new(|cx| {
            let mut r = Reader::new(w, cx, root, Vec::new());
            r.appearance.font = 15;
            r.appearance.spacing = 1.5;
            r.appearance.night = true;
            r.appearance.sidebar = false;
            r
        })
    })?;
    let paint = |cx: &mut HeadlessAppContext| repaint(window, cx);
    let capture = |cx: &mut HeadlessAppContext, name: &str| -> Result<()> {
        if let Some(dir) = dest {
            cx.capture_screenshot(window.into())?
                .save(dir.join(format!("{name}.png")))?;
        }
        Ok(())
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
    let pointer = |cx: &mut HeadlessAppContext, from, to, button, count| {
        gesture(window, cx, from, to, button, count)
    };
    let click = |cx: &mut HeadlessAppContext, x: f32, y: f32| {
        let p = point(px(x), px(y));
        pointer(cx, p, p, MouseButton::Left, 1)
    };
    let clipboard = |cx: &HeadlessAppContext| {
        window.read_with(cx, |_, cx| {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default()
        })
    };
    let state = |cx: &HeadlessAppContext| {
        window.read_with(cx, |r, _| {
            let flow = r.flow.as_ref().unwrap();
            let rect = flow.handle.0.borrow().base_handle.bounds();
            (
                r.immersive,
                r.panel_visible(),
                r.reading.as_ref().unwrap().page.position,
                rect,
            )
        })
    };
    paint(cx)?;
    window.update(cx, |r, w, cx| {
        r.perform(Action::Open(book.id.clone()), w, cx)
    })?;
    paint(cx)?;
    let normal = state(cx)?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    check_drag_regions(
        cx,
        window,
        &[
            (217., 30., true),
            (375., 30., true), // book title and free space
            (609., 30., true),
            (635., 30., false), // bookmark
            (678., 30., false), // focus
        ],
    )?;
    let locate = |cx: &HeadlessAppContext, prefix: &str, x: f32| {
        window.read_with(cx, |r, _| {
            let f = r.flow.as_ref().unwrap();
            let scroll = &f.handle.0.borrow().base_handle;
            let i = f
                .rows
                .iter()
                .position(|l| l.text.starts_with(prefix))
                .unwrap();
            point(
                scroll.bounds().center().x - f.width * 0.5 + px(x),
                scroll.bounds().top() + scroll.offset().y + f.line_height * (i as f32 + 0.5),
            )
        })
    };
    ensure!(
        f32::from(normal.3.size.height) % 23. == 0.,
        "Partial bottom row"
    );
    let from = locate(cx, "先是", 1.)?;
    let sixth = locate(cx, "先是", 91.)?;
    pointer(cx, from, sixth, MouseButton::Left, 1)?;
    key(cx, "cmd-c")?;
    ensure!(
        clipboard(cx)? == "先是河边那间",
        "CJK hit test failed: {:?}",
        clipboard(cx)?
    );
    let word = locate(cx, "先是", 142.)?;
    pointer(cx, word, word, MouseButton::Left, 2)?;
    key(cx, "cmd-c")?;
    ensure!(
        clipboard(cx)? == "🕰️",
        "A grapheme was split: {:?}",
        clipboard(cx)?
    );
    key(cx, "escape")?;
    let to = locate(cx, "“赶得上", 630.)?;
    let two = format!("{}\n{}", paragraph, body.lines().nth(3).unwrap());
    pointer(cx, from, to, MouseButton::Left, 1)?;
    key(cx, "cmd-c")?;
    ensure!(
        clipboard(cx)? == two,
        "Copy broke a wrap, emoji or paragraph: {:?}",
        clipboard(cx)?
    );
    ensure!(state(cx)? == normal, "Selecting text moved the reader");
    capture(cx, "selection")?;
    pointer(cx, from, from, MouseButton::Right, 1)?;
    window.read_with(cx, |r, _| {
        assert!(r.flow.as_ref().unwrap().copy_menu.is_some())
    })?;
    capture(cx, "copy-menu")?;
    // Clear the fake platform clipboard first so this checks the button, not the last keystroke.
    window.update(cx, |_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()))
    })?;
    let pop = window.read_with(cx, |r, _| r.selection_menu_bounds(from))?;
    ensure!(pop.top() > to.y, "floating actions cover selected text");
    click(cx, f32::from(pop.left()) + 31., f32::from(pop.center().y))?;
    window.read_with(cx, |r, _| {
        assert!(r.flow.as_ref().unwrap().copy_menu.is_none())
    })?;
    ensure!(clipboard(cx)? == two, "Context copy changed the range");
    key(cx, "escape")?;
    pointer(cx, to, from, MouseButton::Left, 1)?;
    key(cx, "ctrl-c")?;
    ensure!(clipboard(cx)? == two, "Reverse selection failed");
    key(cx, "t")?;
    window.update(cx, |r, w, cx| r.perform(Action::Size(2), w, cx))?;
    paint(cx)?;
    key(cx, "ctrl-c")?;
    ensure!(clipboard(cx)? == two, "Selection lost on reflow");
    key(cx, "tab")?;
    let focus = state(cx)?;
    ensure!(
        focus.0 && !focus.1 && focus.2 == normal.2 && focus.3.size.height > normal.3.size.height,
        "Focus mode failed: {focus:?}"
    );
    key(cx, "cmd-c")?;
    ensure!(clipboard(cx)? == two, "Selection lost when controls hidden");
    key(cx, "escape")?;
    let restored = state(cx)?;
    ensure!(
        !restored.0 && restored.1 && restored.2 == normal.2,
        "Escape did not restore outline"
    );
    key(cx, "escape")?;
    key(cx, "t")?;
    let p = locate(cx, "先是", 38.)?;
    pointer(cx, p, p, MouseButton::Left, 3)?;
    key(cx, "cmd-c")?;
    ensure!(
        clipboard(cx)? == paragraph,
        "Triple click must include the whole paragraph"
    );
    key(cx, "cmd-a")?;
    key(cx, "cmd-c")?;
    ensure!(
        clipboard(cx)? == *body,
        "Select chapter included the next chapter"
    );
    key(cx, "escape")?;
    let a = locate(cx, "他笑了", 1.)?;
    let b = locate(cx, "第二章", 630.)?;
    pointer(cx, a, b, MouseButton::Left, 1)?;
    key(cx, "cmd-c")?;
    ensure!(
        clipboard(cx)?
            == format!(
                "{}\n{}",
                body.lines().last().unwrap(),
                expected[1].1.lines().next().unwrap()
            ),
        "EPUB chapter boundary was not copied correctly"
    );
    key(cx, "escape")?;
    // Height now fits complete rows at the new font size.
    let resized = state(cx)?;
    ensure!(
        resized.2 == normal.2 && !resized.0 && !resized.1,
        "Font change moved the anchor"
    );
    click(cx, 681., 30.)?;
    ensure!(state(cx)?.0, "Focus button did not hide controls");
    capture(cx, "focus")?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    check_drag_regions(cx, window, &[(362., 12., true), (38., 21., true)])?;
    let p = locate(cx, "先是", 1.)?;
    let q = locate(cx, "先是", 103.)?;
    pointer(cx, p, q, MouseButton::Left, 1)?;
    key(cx, "cmd-c")?;
    ensure!(
        state(cx)?.0 && clipboard(cx)? == "先是河边那间",
        "Focus drag did not select text"
    );
    click(cx, 12., 360.)?;
    ensure!(state(cx)?.0, "Clearing selection also toggled focus mode");
    click(cx, 12., 360.)?;
    ensure!(state(cx)? == resized, "Margin did not restore normal mode");
    click(cx, 705., 360.)?;
    ensure!(state(cx)?.0, "Right margin did not enter focus mode");
    key(cx, "tab")?;
    ensure!(state(cx)? == resized, "Tab did not restore controls");
    key(cx, "escape")?;
    window.read_with(cx, |s, _| assert!(s.reading.is_none() && !s.immersive))?;
    ensure!(
        library.book(&book.id)?.position == normal.2,
        "Selecting text changed the saved location"
    );
    capture(cx, "shelf-compact")?;
    let tool = |cx: &mut HeadlessAppContext, cmd: Tool| -> Result<()> {
        window.update(cx, |r, w, cx| r.perform(Action::Tool(cmd), w, cx))?;
        paint(cx)
    };
    let pick = |cx: &mut HeadlessAppContext, index: usize| -> Result<()> {
        let button = window.read_with(cx, |s, _| {
            let rect = s.selection_menu_bounds(
                s.flow
                    .as_ref()
                    .unwrap()
                    .copy_menu
                    .expect("selection actions should open automatically"),
            );
            point(
                rect.left() + px(6.) + (rect.size.width - px(12.)) * ((index as f32 + 0.5) / 7.),
                rect.center().y,
            )
        })?;
        click(cx, button.x.into(), button.y.into())
    };
    window.update(cx, |s, w, cx| {
        s.perform(Action::Open(book.id.clone()), w, cx)
    })?;
    paint(cx)?;
    let a = locate(cx, "先是", 1.)?;
    let b = locate(cx, "先是", 103.)?;
    pointer(cx, a, b, MouseButton::Left, 1)?;
    capture(cx, "actions-text")?;
    pick(cx, 5)?;
    window.read_with(cx, |s, _| assert!(matches!(&s.tools.overlay, Some(tools::Overlay::Share(excerpt)) if excerpt.contains("先是河边那间") && excerpt.contains("末班渡船"))))?;
    tool(cx, Tool::CopyExcerpt)?;
    ensure!(
        clipboard(cx)?.contains("第一章"),
        "share attribution missing"
    );
    pointer(cx, a, a, MouseButton::Right, 1)?;
    pick(cx, 3)?;
    window.read_with(cx, |s, _| assert!(matches!(&s.tools.overlay, Some(tools::Overlay::Translate(text)) if text == "先是河边那间")))?;
    key(cx, "escape")?;
    pointer(cx, a, a, MouseButton::Right, 1)?;
    pick(cx, 2)?;
    window.read_with(cx, |s, _| {
        assert!(matches!(s.tools.overlay, Some(tools::Overlay::Lookup(_))))
    })?;
    tool(cx, Tool::Text(Intent::Search))?;
    window.read_with(cx, |s, _| {
        assert!(s.panel_visible() && s.tools.pane == Pane::Find);
        assert_eq!(s.tools.query.value, "先是河边那间");
        assert_eq!(s.tools.hits.len(), 1);
    })?;
    tool(cx, Tool::ClosePanel)?;
    pointer(cx, a, a, MouseButton::Right, 1)?;
    pick(cx, 1)?;
    let entry = library.annotations(&book.id)?;
    ensure!(
        entry.len() == 1 && entry[0].entry.underline && entry[0].excerpt == "先是河边那间",
        "Missing underline: {entry:?}"
    );
    capture(cx, "underlined")?;
    click(cx, f32::from(a.x) + 8., f32::from(a.y))?;
    pick(cx, 4)?;
    ensure!(
        window.read_with(cx, |r, _| r.editing_note())?,
        "note editor not opened"
    );
    window.update(cx, |s, w, cx| {
        s.replace_and_mark_text_in_range(None, "he", Some(2..2), w, cx);
        s.replace_text_in_range(None, "河边的修表铺，呼应了结尾。", w, cx);
    })?;
    key(cx, "enter")?;
    window.update(cx, |s, w, cx| {
        s.replace_text_in_range(None, "下一次再读时留意钟声。", w, cx)
    })?;
    paint(cx)?;
    capture(cx, "note")?;
    key(cx, "cmd-enter")?;
    let annotated = library.annotations(&book.id)?;
    ensure!(
        annotated.len() == 1 && annotated[0].entry.note.contains("。\n下一次"),
        "IME or note lost: {annotated:?}"
    );
    tool(cx, Tool::Tab(Pane::Notes))?;
    capture(cx, "notes")?;
    tool(cx, Tool::GoNote(0))?;
    key(cx, "cmd-c")?;
    ensure!(clipboard(cx)? == "先是河边那间", "jump lost note range");
    tool(cx, Tool::EditNote(0))?;
    key(cx, "cmd-a")?;
    window.update(cx, |s, w, cx| {
        s.replace_text_in_range(None, "改完的批注", w, cx)
    })?;
    key(cx, "cmd-enter")?;
    ensure!(
        library.annotations(&book.id)?[0].entry.note == "改完的批注",
        "note edit lost"
    );
    key(cx, "cmd-f")?;
    window.update(cx, |s, w, cx| s.replace_text_in_range(None, "钥匙", w, cx))?;
    paint(cx)?;
    let found = window.read_with(cx, |r, _| r.tools.hits.len())?;
    ensure!(found >= 2, "reader search failed, got {found}");
    capture(cx, "find")?;
    key(cx, "enter")?;
    key(cx, "cmd-c")?;
    ensure!(clipboard(cx)? == "钥匙", "search navigation lost selection");
    tool(cx, Tool::ClosePanel)?;
    tool(cx, Tool::Format)?;
    capture(cx, "format")?;
    for cmd in [
        Tool::Margin(-8),
        Tool::Spacing(0.1),
        Tool::Indent,
        Tool::Gap,
        Tool::Face(Face::Sans),
        Tool::Page(Turn::Horizontal),
    ] {
        tool(cx, cmd)?;
    }
    capture(cx, "format-alternate")?;
    tool(cx, Tool::Close)?;
    window.read_with(cx, |s, _| {
        assert_eq!(appearance::Appearance::load(&s.root), s.appearance)
    })?;
    tool(cx, Tool::Reset)?;
    tool(cx, Tool::Chapter(1))?;
    tool(cx, Tool::Chapter(-1))?;
    let old = state(cx)?.2;
    key(cx, "escape")?;
    window.update(cx, |s, w, cx| {
        s.perform(Action::Open(book.id.clone()), w, cx)
    })?;
    paint(cx)?;
    ensure!(state(cx)?.2 == old, "restart lost text position");
    window.read_with(cx, |s, _| {
        assert_eq!(s.reading.as_ref().unwrap().annotations.len(), 1)
    })?;
    tool(cx, Tool::EditNote(0))?;
    tool(cx, Tool::DeleteNote)?;
    ensure!(
        library.annotations(&book.id)?.is_empty(),
        "removed note remained in library"
    );
    println!(
        "Annotation tap, IME, multiline notes, search, typography, chapter jumps and deletion OK"
    );

    println!(
        "EPUB drag, reverse drag, copy, chapter boundaries, reflow, focus mode, outline and saved position OK"
    );
    Ok(())
}

/// Exercise the actual controls at the desktop window's minimum size.
pub(super) fn narrow(cx: &mut HeadlessAppContext, tmp: &Path, dest: Option<&Path>) -> Result<()> {
    let root = tmp.join("small-library");
    let mut db = Library::open(&root)?;
    let path = tmp.join("末班渡船 · 试读.epub");
    let book = db.import(path)?;
    let window = cx.open_window(size(px(320.), px(360.)), |w, app| {
        app.new(|cx| {
            let mut r = Reader::new(w, cx, root, Vec::new());
            r.appearance.font = 15;
            r
        })
    })?;
    let paint = |cx: &mut HeadlessAppContext| repaint(window, cx);
    let capture = |cx: &mut HeadlessAppContext, name: &str| -> Result<()> {
        if let Some(dir) = dest {
            cx.capture_screenshot(window.into())?
                .save(dir.join(format!("narrow-{name}.png")))?;
        }
        Ok(())
    };
    let click = |cx: &mut HeadlessAppContext, x: f32, y: f32| {
        let p = point(px(x), px(y));
        gesture(window, cx, p, p, MouseButton::Left, 1)
    };
    let command = |cx: &mut HeadlessAppContext, a: Action| -> Result<()> {
        window.update(cx, |s, w, cx| s.perform(a, w, cx))?;
        paint(cx)
    };
    paint(cx)?;
    capture(cx, "shelf")?;
    command(cx, Action::Sidebar)?;
    capture(cx, "sidebar")?;
    command(cx, Action::Open(book.id.clone()))?;
    capture(cx, "reading")?;
    let bounds = window.read_with(cx, |s, _| s.tools.progress_bounds.get())?;
    ensure!(
        bounds.left() >= px(42.)
            && bounds.center().x == px(160.)
            && bounds.size.width >= px(220.)
            && bounds.bottom() <= px(322.),
        "two-row footer bounds {bounds:?}"
    );
    click(cx, 160., 283.)?;
    ensure!(
        window.read_with(cx, |s, _| s.panel_visible()
            && s.tools.pane == Pane::Contents)?,
        "chapter caption missed"
    );
    command(cx, Action::Tool(Tool::ClosePanel))?;
    click(cx, 95., 339.)?;
    ensure!(
        window.read_with(cx, |s, _| s.panel_visible() && s.tools.pane == Pane::Notes)?,
        "notes missed"
    );
    command(cx, Action::Tool(Tool::ClosePanel))?;
    click(cx, 160., 339.)?;
    ensure!(
        window.read_with(cx, |s, _| s.appearance.night)?,
        "theme missed"
    );
    click(cx, 225., 339.)?;
    ensure!(
        window.read_with(cx, |s, _| matches!(
            s.tools.overlay,
            Some(tools::Overlay::Format)
        ))?,
        "Aa missed"
    );
    capture(cx, "format")?;
    cx.update_window(window.into(), |_, w, cx| {
        let position = point(px(135.), px(168.));
        w.simulate_mouse_move(position, cx);
        w.dispatch_event(
            ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-506.))),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    })?;
    paint(cx)?;
    capture(cx, "more")?;
    click(cx, 243., 241.)?;
    ensure!(
        window.read_with(cx, |s, _| s.appearance.turn == Turn::Horizontal)?,
        "missing scrollable page controls"
    );
    command(cx, Action::Tool(Tool::Page(Turn::Scroll)))?;
    command(cx, Action::Tool(Tool::Close))?;
    click(cx, 30., 339.)?;
    ensure!(
        window.read_with(cx, |s, _| s.panel_visible() && !s.docked())?,
        "chapter missed"
    );
    capture(cx, "drawer")?;
    click(cx, 289., 210.)?;
    ensure!(
        window.read_with(cx, |s, _| !s.panel_visible())?,
        "drawer did not close"
    );
    click(cx, 290., 339.)?;
    ensure!(
        window.read_with(cx, |s, _| s.editing_query())?,
        "search missed"
    );
    window.update(cx, |s, w, cx| s.replace_text_in_range(None, "钥匙", w, cx))?;
    paint(cx)?;
    capture(cx, "find")?;
    command(cx, Action::Tool(Tool::Hit(0)))?;
    ensure!(
        window.read_with(cx, |s, _| !s.panel_visible()
            && s.flow.as_ref().unwrap().selected().is_some())?,
        "search did not dismiss the compact drawer"
    );
    command(cx, Action::Tool(Tool::Text(Intent::Note)))?;
    capture(cx, "note")?;
    command(cx, Action::Tool(Tool::Close))?;
    command(cx, Action::Jump(Location::default()))?;
    click(cx, 294., 307.)?;
    ensure!(
        window.read_with(cx, |s, _| s.reading.as_ref().unwrap().page.position.part
            == 1)?,
        "next chapter missed"
    );
    click(cx, 26., 307.)?;
    ensure!(
        window.read_with(cx, |s, _| s.reading.as_ref().unwrap().page.position.part
            == 0)?,
        "previous chapter missed"
    );
    let start = bounds.origin + point(px(2.), px(10.));
    let end = bounds.center();
    let drag = |cx: &mut HeadlessAppContext| -> Result<()> {
        cx.update_window(window.into(), |_, w, cx| {
            w.simulate_mouse_move(start, cx);
            w.dispatch_event(
                MouseDownEvent {
                    position: start,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.dispatch_event(
                MouseMoveEvent {
                    position: end,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })?;
        paint(cx)?;
        ensure!(
            window.read_with(cx, |s, _| s.tools.scrub == Some(0.5)
                && s.reading.as_ref().unwrap().page.position == Location::default())?,
            "scrub committed before release"
        );
        Ok(())
    };
    let release = |cx: &mut HeadlessAppContext| -> Result<()> {
        cx.update_window(window.into(), |_, w, cx| {
            w.dispatch_event(
                MouseUpEvent {
                    position: end,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })?;
        paint(cx)
    };
    drag(cx)?;
    cx.update_window(window.into(), |_, w, cx| {
        w.dispatch_event(
            KeyDownEvent {
                keystroke: Keystroke::parse("escape").unwrap(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
    })?;
    release(cx)?;
    ensure!(
        db.book(&book.id)?.position == Location::default(),
        "cancel changed progress"
    );
    drag(cx)?;
    capture(cx, "scrubbing")?;
    release(cx)?;
    let at = db.book(&book.id)?.position;
    ensure!(
        at.part == 1 && at.offset > 0,
        "scrub missed within-chapter anchor {at:?}"
    );
    capture(cx, "night")?;
    println!(
        "320x360 controls, typography, drawer, notes, chapter switches, scrub cancel and commit OK"
    );
    Ok(())
}
