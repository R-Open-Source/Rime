//! Run against a disposable, initially empty server. Only generated books are uploaded.
use rime_core::{Library, Location, SyncConfig, sha_file};
use rime_protocol::{BLOCK, Catalog, Meta, Progress, ShelfEdit, Upload, digest, encode};
use rusqlite::{Connection, params};
use std::{env, fs, io::Write};
use uuid::Uuid;

#[test]
#[ignore = "requires an empty disposable Rime server"]
fn sync_across_devices() -> anyhow::Result<()> {
    let cfg = SyncConfig {
        server: env::var("RIME_TEST_SERVER")?,
        token: env::var("RIME_TEST_TOKEN")?,
    };
    let root = tempfile::tempdir()?;
    let name = root.path().join("读完以后.txt");
    let text = "第一章 开端\n这里有一棵老树。\n第二章 海边\n月亮在天边。\n第三章 夜航\n".to_owned()
        + &"雨落下的时候，钟声刚刚响起。\n".repeat(65536);
    fs::write(&name, &text)?;
    let mut a = Library::open(root.path().join("a"))?;
    let mut b = Library::open(root.path().join("b"))?;
    let book = a.import(&name)?;
    let id = &book.id;
    let pos = |part| Location { part, offset: 0 };
    let url = format!("{}/v1/books", cfg.server);
    let token = format!("Bearer {}", cfg.token);
    let catalog: Catalog = ureq::get(&url)
        .header("authorization", &token)
        .call()?
        .body_mut()
        .read_json()?;
    assert!(catalog.items.is_empty(), "use a disposable empty library");
    let meta = Meta {
        id: id.clone(),
        title: book.title.clone(),
        format: book.format.clone(),
        bytes: book.bytes,
        parts: book.parts,
    };
    let register = || -> anyhow::Result<Upload> {
        Ok(ureq::post(&url)
            .header("authorization", &token)
            .send_json(&meta)?
            .body_mut()
            .read_json()?)
    };
    assert_eq!(register()?.offset, 0);
    let raw = &text.as_bytes()[..BLOCK];
    let (codec, wire) = encode(raw, true)?;
    let put = |checksum: &str| {
        ureq::put(format!("{url}/{id}/blocks/0"))
            .header("authorization", &token)
            .header("x-codec", codec)
            .header("x-sha256", checksum)
            .send(&wire)
    };
    assert!(put("bad").is_err());
    assert_eq!(register()?.offset, 0);
    put(&digest(raw))?;
    assert_eq!(register()?.offset, BLOCK as u64);
    a.save(id, pos(1))?;
    a.toggle_mark(id, pos(1), "海边")?;
    let sent = a.sync(&cfg)?;
    assert!(sent.sent_bytes > 0 && sent.sent_bytes < book.bytes / 4 && sent.uploaded == 1);
    assert_eq!(a.sync(&cfg)?.sent_bytes, 0);
    // One verified block was written before the second device lost connectivity.
    let mut partial = fs::File::create(root.path().join("b/incoming").join(format!("{id}.part")))?;
    partial.write_all(raw)?;
    partial.write_all(b"partial")?;
    drop(partial);
    let got = b.sync(&cfg)?;
    assert_eq!(got.received_bytes, sent.sent_bytes);
    assert_eq!(got.downloaded, 1);
    assert_eq!(sha_file(&b.original(id)?)?, *id);
    assert_eq!(b.book(id)?.position, pos(1));
    assert_eq!(b.marks(id)?[0].label, "海边");
    b.save(id, pos(0))?;
    a.save(id, pos(2))?;
    a.toggle_mark(id, pos(1), "")?;
    a.sync(&cfg)?;
    assert_eq!(b.sync(&cfg)?.conflicts, 1);
    assert_eq!(b.book(id)?.conflict, Some(pos(2)));
    assert_eq!(b.book(id)?.position, pos(0));
    assert!(b.marks(id)?.is_empty());
    drop(b);
    let mut b = Library::open(root.path().join("b"))?;
    assert_eq!(b.book(id)?.conflict, Some(pos(2)));
    b.resolve(id, true)?;
    b.sync(&cfg)?;
    a.sync(&cfg)?;
    assert_eq!(a.book(id)?.position, pos(0));
    assert_eq!(a.book(id)?.revision, 3);
    assert_eq!(b.sync(&cfg)?.received_bytes, 0);

    // The server commits, but the app is killed before it can consume the reply.
    // Leave the exact in-flight operation on disk, then advance again while offline.
    a.save(id, pos(1))?;
    drop(a);
    let state = Connection::open(root.path().join("a/library.sqlite3"))?;
    let lost = state.query_row(
        "SELECT seq,revision,(SELECT val FROM settings WHERE key='device') FROM books WHERE id=?",
        [id],
        |row| {
            Ok(Progress {
                device: row.get(2)?,
                seq: row.get(0)?,
                base: row.get(1)?,
                op: Uuid::new_v4().to_string(),
                position: pos(1),
            })
        },
    )?;
    state.execute(
        "INSERT INTO outbox(book,payload) VALUES(?,?)",
        params![id, serde_json::to_string(&lost)?],
    )?;
    drop(state);
    let response = ureq::put(format!("{url}/{id}/progress"))
        .header("authorization", &token)
        .send_json(&lost)?;
    assert_eq!(response.status().as_u16(), 200);
    drop(response);
    let mut a = Library::open(root.path().join("a"))?;
    let latest = Location { part: 2, offset: 2 };
    a.record_position(id, latest, 0.19, true)?;
    a.toggle_mark(id, latest, "滚动位置")?;
    let recovery = a.sync(&cfg)?;
    assert_eq!((recovery.sent_bytes, recovery.conflicts), (0, 0));
    assert_eq!(a.book(id)?.revision, 5);
    assert!(!a.book(id)?.dirty);
    let refreshed = b.sync(&cfg)?;
    assert_eq!((refreshed.sent_bytes, refreshed.received_bytes), (0, 0));
    assert_eq!(b.book(id)?.position, latest);
    assert_eq!(b.marks(id)?[0].position, latest);
    // Displaying the synced anchor on a narrower screen must not publish
    // the local page boundary as a new remote reading position.
    let narrow = b.page(
        id,
        latest,
        rime_core::Layout {
            columns: 14,
            rows: 6,
        },
    )?;
    b.displayed(id, latest, &narrow, false)?;
    assert_eq!(b.book(id)?.position, latest);
    assert!(!b.book(id)?.dirty);
    assert_eq!(b.book(id)?.revision, 5);
    let comic = root.path().join("三帧.cbz");
    let mut zip = zip::ZipWriter::new(fs::File::create(&comic)?);
    for n in 1..=3 {
        zip.start_file(format!("{n}.png"), zip::write::SimpleFileOptions::default())?;
        zip.write_all(&[n; 25000])?;
    }
    zip.finish()?;
    let comic = a.import(&comic)?;
    let first = a.page(&comic.id, pos(0), Default::default())?;
    a.displayed(&comic.id, pos(0), &first, false)?;
    assert_eq!(a.sync(&cfg)?.sent_bytes, comic.bytes);
    assert_eq!(b.sync(&cfg)?.received_bytes, comic.bytes);
    assert_eq!(sha_file(&b.original(&comic.id)?)?, comic.id);
    assert_eq!(b.book(&comic.id)?.revision, 1);
    assert_eq!(b.book(&comic.id)?.progress, 1. / 3.);
    b.save(&comic.id, pos(2))?;
    b.send_reading(&cfg, &comic.id)?;
    assert_eq!(a.sync(&cfg)?.received_bytes, 0);
    assert_eq!(a.book(&comic.id)?.position, pos(2));
    // Rename and position are independent. Keep bookmarks and do not re-upload
    // a byte of book content, including when restoring the same local copy.
    a.rename_book(id, "  清晨的海边  ")?;
    b.save(id, pos(1))?;
    b.sync(&cfg)?;
    assert_eq!(a.sync(&cfg)?.sent_bytes, 0);
    assert_eq!(a.book(id)?.position, pos(1));
    b.sync(&cfg)?;
    assert_eq!(b.book(id)?.title, "清晨的海边");
    assert_eq!(b.marks(id)?[0].position, latest);
    // Personal notes are independent of bookmarks, shelf names and progress.
    let range = rime_core::TextRange {
        start: pos(0),
        end: Location { part: 1, offset: 3 },
    };
    a.save_annotation(id, None, range, true, "等风来")?;
    let local = a.annotations(id)?.remove(0).entry;
    a.send_reading(&cfg, id)?;
    assert_eq!(b.sync(&cfg)?.received_bytes, 0);
    let got = b.annotations(id)?.remove(0);
    assert_eq!(got.entry, local);
    assert!(got.excerpt.contains("开端"));
    assert_eq!(b.marks(id)?.len(), 1);
    b.save_annotation(id, Some(&local.id), range, true, "新批注")?;
    a.save_annotation(id, Some(&local.id), range, false, "另一台的想法")?;
    a.sync(&cfg)?;
    b.sync(&cfg)?;
    a.sync(&cfg)?;
    let both = a.annotations(id)?;
    assert_eq!(both.len(), 2);
    for saved in both {
        a.save_annotation(id, Some(&saved.entry.id), range, false, "")?;
    }
    a.sync(&cfg)?;
    b.sync(&cfg)?;
    assert!(b.annotations(id)?.is_empty());
    assert_eq!(a.book(id)?.position, pos(1));
    // Exercise pagination without uploading any original books again.
    for i in 0..55 {
        b.save_annotation(id, None, range, i % 2 == 0, &format!("test {i}"))?;
    }
    assert_eq!(b.sync(&cfg)?.sent_bytes, 0);
    a.sync(&cfg)?;
    assert_eq!(a.annotations(id)?.len(), 55);
    // Read offline, mark the new position, then remove the book before
    // connecting. A different device must restore the latest local changes.
    b.save(id, pos(2))?;
    b.toggle_mark(id, pos(2), "离线书签")?;
    b.set_trashed(id, true)?;
    assert_eq!(b.sync(&cfg)?.sent_bytes, 0);
    a.sync(&cfg)?;
    assert!(a.books()?.iter().all(|book| book.id != *id));
    assert!(
        a.inventory()?
            .iter()
            .any(|book| book.id == *id && book.trashed)
    );
    assert_eq!(sha_file(&a.original(id)?)?, *id);
    // A fresh device lists a trashed book without downloading the original.
    let mut c = Library::open(root.path().join("c"))?;
    c.sync(&cfg)?;
    assert!(
        c.inventory()?
            .iter()
            .any(|book| book.id == *id && book.trashed && book.cloud_only)
    );
    assert!(!c.original(id)?.exists());
    c.set_trashed(id, false)?;
    assert_eq!(c.sync(&cfg)?.downloaded, 1);
    assert_eq!(sha_file(&c.original(id)?)?, *id);
    assert_eq!(c.book(id)?.title, "清晨的海边");
    assert_eq!(c.book(id)?.position, pos(2));
    let marks = c.marks(id)?;
    assert_eq!(marks.len(), 2);
    assert!(marks.iter().any(|m| m.position == latest));
    assert!(
        marks
            .iter()
            .any(|m| m.label == "离线书签" && m.position == pos(2))
    );
    assert_eq!(b.sync(&cfg)?.received_bytes, 0);
    assert!(!b.book(id)?.trashed);
    assert_eq!(b.book(id)?.position, pos(2));
    // A stale retry may never resurrect a deletion or overwrite a later name.
    a.sync(&cfg)?;
    b.rename_book(id, "先同步的标题")?;
    a.rename_book(id, "另一端的旧标题")?;
    b.sync(&cfg)?;
    assert_eq!(a.sync(&cfg)?.shelf_conflicts, 1);
    assert_eq!(a.book(id)?.title, "先同步的标题");
    c.set_trashed(id, true)?;
    b.set_trashed(id, true)?;
    b.sync(&cfg)?;
    b.set_trashed(id, false)?;
    b.sync(&cfg)?;
    assert_eq!(c.sync(&cfg)?.shelf_conflicts, 1);
    assert!(!c.book(id)?.trashed);
    assert_eq!(c.sync(&cfg)?.shelf_conflicts, 0);
    // An older client may have advanced its cursor past a deletion without
    // understanding the shelf metadata. An upgraded client must replay it.
    a.sync(&cfg)?;
    b.set_trashed(&comic.id, true)?;
    b.sync(&cfg)?;
    let old = Connection::open(root.path().join("a/library.sqlite3"))?;
    old.execute("DELETE FROM settings WHERE key='shelf_cursor'", [])?;
    old.execute(
        "INSERT OR REPLACE INTO settings VALUES('cursor','999999')",
        [],
    )?;
    drop(old);
    assert_eq!(a.sync(&cfg)?.received_bytes, 0);
    assert!(a.book(&comic.id)?.trashed);
    a.set_trashed(&comic.id, false)?;
    a.sync(&cfg)?;
    b.sync(&cfg)?;
    assert!(!b.book(&comic.id)?.trashed);
    // Server committed a deletion but its response never reached the app.
    // Undo while offline, then ensure the very next sync honours the undo.
    let local = Connection::open(root.path().join("b/library.sqlite3"))?;
    let base = local.query_row("SELECT trash_version FROM shelf WHERE book=?", [id], |r| {
        r.get(0)
    })?;
    let removal = ShelfEdit::Trash {
        base,
        trashed: true,
    };
    b.set_trashed(id, true)?;
    local.execute(
        "INSERT INTO shelf_outbox VALUES(?,'trash',?)",
        params![id, serde_json::to_string(&removal)?],
    )?;
    drop(local);
    drop(
        ureq::put(format!("{url}/{id}/shelf"))
            .header("authorization", &token)
            .send_json(&removal)?,
    );
    drop(b);
    a.sync(&cfg)?;
    assert!(a.book(id)?.trashed);
    let mut b = Library::open(root.path().join("b"))?;
    b.set_trashed(id, false)?;
    let undo = b.sync(&cfg)?;
    assert_eq!((undo.shelf_conflicts, undo.sent_bytes), (0, 0));
    a.sync(&cfg)?;
    assert!(!a.book(id)?.trashed);
    assert_eq!(a.book(id)?.mark_count, 2);
    let new_file = root.path().join("从未上传.txt");
    fs::write(&new_file, "丢弃的文件应留在本机")?;
    let unpublished = c.import(&new_file)?;
    c.set_trashed(&unpublished.id, true)?;
    assert_eq!(c.sync(&cfg)?.uploaded, 0);
    b.sync(&cfg)?;
    assert_eq!(b.inventory()?.len(), 2);
    assert!(
        a.sync(&SyncConfig {
            server: cfg.server,
            token: "x".repeat(40)
        })
        .is_err()
    );
    println!(
        "Verified {} bytes, resumed after {BLOCK}, sent {} bytes, recovered lost reply at rev 5",
        book.bytes, sent.sent_bytes
    );
    Ok(())
}
