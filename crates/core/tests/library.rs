use rread_core::{Layout, Library, Location, sha_file};
use std::{fs, io::Write, path::Path};

fn archive(path: &Path, items: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, text) in items {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}
#[test]
fn real_files_survive_reopen_and_reflow() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("早班车.txt");
    let text = "第一章 灯\n路上有一盏灯🌟\n今天去哪里？\n第二章 云\n回到海边\n";
    fs::write(&src, text)?;
    let root = tmp.path().join("library");
    let mut lib = Library::open(&root)?;
    let b = lib.import(&src)?;
    assert_eq!(b.parts, 2);
    assert_eq!(b.id, sha_file(&src)?);
    let same = tmp.path().join("改了文件名.txt");
    fs::copy(&src, &same)?;
    assert_eq!(lib.import(same)?.id, b.id);
    let layout = Layout {
        columns: 12,
        rows: 2,
    };
    let mut at = Location::default();
    let mut all = String::new();
    loop {
        let page = lib.page(&b.id, at, layout)?;
        all += &page.text;
        if let Some(next) = page.next {
            assert_eq!(lib.page(&b.id, next, layout)?.prev, Some(at));
            at = next;
        } else {
            break;
        }
    }
    assert_eq!(all.replace('\n', ""), text.replace('\n', ""));
    lib.save(&b.id, at)?;
    lib.toggle_mark(&b.id, at, "海边")?;
    drop(lib);
    fs::remove_file(src)?;
    let mut lib = Library::open(&root)?;
    assert_eq!(lib.books()?.len(), 1);
    assert_eq!(lib.book(&b.id)?.position, at);
    assert!(lib.book(&b.id)?.dirty);
    assert!(
        lib.page(&b.id, at, Layout::default())?
            .text
            .contains("海边")
    );
    assert_eq!(lib.marks(&b.id)?[0].position, at);
    lib.toggle_mark(&b.id, at, "")?;
    assert!(lib.marks(&b.id)?.is_empty());
    Ok(())
}
#[test]
fn cbz_natural_order_and_no_zip_slip() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Test.cbz");
    archive(
        &path,
        &[
            ("10.png", "ten"),
            ("2.png", "two"),
            ("1.png", "one"),
            ("../evil.png", "evil"),
            ("__MACOSX/2.jpg", "metadata"),
        ],
    );
    let mut lib = Library::open(tmp.path())?;
    let b = lib.import(path)?;
    assert_eq!(b.parts, 3);
    let second = lib.page(&b.id, Location { part: 1, offset: 0 }, Layout::default())?;
    assert_eq!(fs::read(second.image.unwrap())?, b"two");
    assert!(!tmp.path().join("evil.png").exists());
    Ok(())
}
#[test]
fn epub_spine_ignores_scripts() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Test.epub");
    archive(
        &path,
        &[
            (
                "META-INF/container.xml",
                r#"<container><rootfile full-path="EPUB/book.opf"/></container>"#,
            ),
            (
                "EPUB/book.opf",
                r#"<package><manifest><item id="one" href="a.xhtml"/><item id="two" href="b.xhtml"/></manifest><spine><itemref idref="two"/><itemref idref="one"/></spine></package>"#,
            ),
            ("EPUB/a.xhtml", "<html><body>末尾</body></html>"),
            (
                "EPUB/b.xhtml",
                "<html><body><h1>开头</h1><p>细雨<em>落下</em></p><script>ignored</script></body></html>",
            ),
        ],
    );
    let mut lib = Library::open(tmp.path())?;
    let b = lib.import(path)?;
    assert_eq!(b.parts, 2);
    assert_eq!(
        lib.page(&b.id, Location::default(), Layout::default())?
            .text,
        "开头\n细雨落下"
    );
    assert_eq!(
        lib.page(&b.id, Location { part: 1, offset: 0 }, Layout::default())?
            .text,
        "末尾"
    );
    Ok(())
}

fn chapter_fixture(path: &Path, chapter: &str) {
    archive(
        path,
        &[
            (
                "META-INF/container.xml",
                r#"<container><rootfile full-path="book.opf"/></container>"#,
            ),
            (
                "book.opf",
                r#"<package><manifest><item id="chapter" href="page.xhtml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#,
            ),
            ("page.xhtml", chapter),
        ],
    );
}

#[test]
fn epub_accepts_standard_xhtml_prologs_without_loading_external_dtds() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut db = Library::open(tmp.path().join("library"))?;
    let path = tmp.path().join("example.epub");
    for header in [
        "<!DOCTYPE html>",
        "\u{feff}<?xml version=\"1.0\"?>\n<!-- 文档头 -->\n<!DOCTYPE html>\n",
        "<?xml version=\"1.0\"?><?book test?><!DOCTYPE html PUBLIC\n'-//W3C//DTD XHTML 1.1//EN'\n'https://example.invalid/xhtml11.dtd'>",
        "<!DOCTYPE html SYSTEM 'missing-local.dtd'>",
        "<!-- <!DOCTYPE html> -->",
    ] {
        chapter_fixture(
            &path,
            &format!(
                "{header}<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>海风&nbsp;&amp; 星光</p><p><![CDATA[<!DOCTYPE html>]]></p></body></html>"
            ),
        );
        let b = db.import(&path)?;
        assert_eq!(b.id, sha_file(&path)?);
        let page = db.page(&b.id, Location::default(), Layout::default())?;
        assert_eq!(page.text, "海风\u{a0}& 星光\n<!DOCTYPE html>");
    }
    Ok(())
}

#[test]
fn epub_rejects_internal_subsets_undeclared_entities_and_malformed_xml() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut db = Library::open(tmp.path().join("library"))?;
    let path = tmp.path().join("bad.epub");
    for chapter in [
        r#"<!DOCTYPE html [<!ENTITY local "ignored">]><html><body>&local;</body></html>"#,
        r#"<!DOCTYPE html [<!ENTITY file SYSTEM "file:///missing">]><html><body>&file;</body></html>"#,
        r#"<!DOCTYPE html><html><body>&unknown;</body></html>"#,
        r#"<!DOCTYPE html><!DOCTYPE html><html><body>text</body></html>"#,
        r#"<!DOCTYPE html><html><body><p>unclosed</body></html>"#,
        r#"<!DOCTYPE html"#,
    ] {
        chapter_fixture(&path, chapter);
        let err = db
            .import(&path)
            .expect_err("invalid XML must not be adopted");
        assert!(format!("{err:#}").contains("EPUB 正文第 1 节"));
    }
    assert!(db.books()?.is_empty());
    assert_eq!(
        fs::read_dir(tmp.path().join("library/originals"))?.count(),
        0
    );
    Ok(())
}

#[test]
fn malformed_books_do_not_create_shelf_entries() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut lib = Library::open(tmp.path())?;
    for (f, body) in [
        ("t.txt", ""),
        ("t.epub", "invalid"),
        ("t.cbz", "invalid"),
        ("file.bin", "junk"),
    ] {
        let path = tmp.path().join(f);
        fs::write(&path, body)?;
        assert!(lib.import(path).is_err());
    }
    assert!(lib.books()?.is_empty());
    assert_eq!(fs::read_dir(tmp.path().join("originals"))?.count(), 0);
    Ok(())
}

#[test]
fn first_open_and_reflow_keep_the_real_anchor() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("雪夜.txt");
    fs::write(&src, "行人踩过积雪。\n".repeat(60))?;
    let mut db = Library::open(tmp.path().join("library"))?;
    let book = db.import(&src)?;
    assert_eq!(book.parts, 1);
    let first = db.page(&book.id, book.position, Layout::default())?;
    assert_eq!(db.book(&book.id)?.progress, 0.);
    db.displayed(&book.id, book.position, &first, false)?;
    let opened = db.book(&book.id)?;
    assert!(opened.dirty && opened.progress > 0. && opened.progress < 1.);
    let anchor = first.next.unwrap();
    let second = db.page(&book.id, anchor, Layout::default())?;
    db.displayed(&book.id, anchor, &second, true)?;
    let changed = db.page(
        &book.id,
        anchor,
        Layout {
            columns: 40,
            rows: 15,
        },
    )?;
    assert_ne!(anchor, changed.position);
    db.displayed(&book.id, anchor, &changed, false)?;
    let saved = db.book(&book.id)?;
    assert_eq!(saved.position, anchor);
    assert_eq!(saved.progress, changed.fraction);
    assert!(saved.progress < 1.);
    Ok(())
}
#[test]
fn continuous_reader_only_persists_visible_utf16_offsets() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("试卷.txt");
    let root = tmp.path().join("db");
    let mut db = Library::open(&root)?;
    let prefix = "第1章 晨光\n🌱露水。\n";
    let body = (1..=16)
        .map(|i| format!("第{i}章 晨光\n🌱露水。\n新的一天。\n"))
        .collect::<String>();
    fs::write(&src, body)?;
    let book = db.import(src)?;
    let snapshot = db.text_window(&book.id, 0..9)?;
    assert_eq!(snapshot.len(), 9);
    assert!(snapshot[0].1.starts_with(prefix));
    assert!(db.text_window(&book.id, 0..13).is_err());
    assert!(db.text_window(&book.id, 15..18).is_err());
    assert!(!db.book(&book.id)?.dirty);
    let here = Location {
        part: 0,
        offset: prefix.encode_utf16().count() as u32,
    };
    db.record_position(&book.id, here, 0.03, true)?;
    let late = Location {
        part: 13,
        offset: 0,
    };
    assert!(db.record_position(&book.id, late, f32::NAN, true).is_err());
    assert!(
        db.record_position(
            &book.id,
            Location {
                part: 12,
                offset: 500
            },
            0.91,
            true
        )
        .is_err()
    );
    let _ = db.text_window(&book.id, 10..16)?;
    drop(db);
    let reopened = Library::open(&root)?.book(&book.id)?;
    assert_eq!(reopened.position, here);
    assert_eq!(reopened.progress, 0.03);
    assert!(reopened.dirty);
    Ok(())
}
