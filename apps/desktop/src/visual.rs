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
    Ok(())
}
