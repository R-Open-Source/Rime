//! Run against a disposable, initially empty server. Only generated books are uploaded.
use super::{Login, Remote, SyncConfig};
use crate::{Library, Location, sha_file};
use rime_protocol::{BLOCK, Catalog, Meta, Progress, ShelfEdit, Upload, digest, encode};
use rime_protocol::{
    Reply,
    reign::{Block, Header, ShelfReply, pack},
};
use rusqlite::{Connection, params};
use std::sync::{Arc, Mutex};
use std::{env, fs, io::Write};
use uuid::Uuid;

#[derive(Default)]
struct MemoryVault(Mutex<std::collections::HashMap<String, Vec<u8>>>);
impl super::Vault for MemoryVault {
    fn read(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("No credential"))
    }
    fn write(&self, key: &str, bytes: &[u8]) -> anyhow::Result<()> {
        // Native Windows Credential Manager limits a generic credential to 2,560 bytes.
        assert!(bytes.len() <= 2560, "record bytes: {}", bytes.len());
        self.0.lock().unwrap().insert(key.into(), bytes.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> anyhow::Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

fn options() -> super::LoginOptions {
    super::LoginOptions {
        remember: true,
        tcp_only: env::var_os("RIME_TEST_TCP").is_some(),
    }
}
fn direct(client: &str, remember: bool) -> anyhow::Result<Login> {
    Login::start(
        &env::var("RIME_TEST_ROUTE")?,
        &env::var("RIME_TEST_PIN")?,
        client,
        super::LoginOptions {
            remember,
            ..options()
        },
    )
}
fn login(client: &str, who: &str) -> anyhow::Result<SyncConfig> {
    let request = direct(client, true)?;
    assert!(
        request
            .permissions
            .iter()
            .any(|p| p.contains("offline_access"))
    );
    request.approve(who, env::var(format!("RIME_TEST_{}", who.to_uppercase()))?)
}
fn transition(name: &str) -> anyhow::Result<()> {
    let file = std::path::PathBuf::from(env::var("RIME_TEST_DIR")?).join(name);
    fs::write(&file, [])?;
    let start = std::time::Instant::now();
    while file.try_exists()? {
        anyhow::ensure!(
            start.elapsed().as_secs() < 80,
            "Service operation timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    Ok(())
}

fn invite(folder: &std::path::Path, public: &str) -> anyhow::Result<(String, String)> {
    fs::write(folder.join("public.tmp"), public)?;
    fs::rename(folder.join("public.tmp"), folder.join("public"))?;
    for _ in 0..800 {
        if folder.join("invite").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let offer = fs::read_to_string(folder.join("invite"))?;
    fs::remove_file(folder.join("invite"))?;
    Ok((offer, fs::read_to_string(folder.join("pin"))?))
}

fn paired() -> anyhow::Result<SyncConfig> {
    let client = "rime-pico";
    let folder = std::path::PathBuf::from(env::var("RIME_TEST_DIR")?);
    let root = folder.join("paired-library");
    let vault = Arc::new(MemoryVault::default());
    let device = super::Device::open(&root, client, vault.clone())?;
    let public = device.info()?.public;
    let (offer, pin) = invite(&folder, &public)?;
    assert!(
        device
            .login(&offer, &"0".repeat(64), "", options())
            .is_err()
    );
    assert!(device.info()?.address.is_empty());
    let offline = super::Device::open(
        &folder.join("offline-key"),
        client,
        Arc::new(MemoryVault::default()),
    )?;
    assert!(
        offline.login(&offer, &pin, "", options()).is_err(),
        "offer was issued to a different device"
    );
    let fixed = fs::read_to_string(folder.join("fixed"))?;
    let fixed_pin = fs::read_to_string(folder.join("fixed-pin"))?;
    let encrypted: serde_json::Value = serde_json::from_str(&fixed)?;
    let text = |key: &str| encrypted[key].as_str().unwrap();
    let request = device.login(&fixed, &fixed_pin, text("address"), options())?;
    assert!(!device.info()?.online);
    request.cancel();
    if folder.join("device-link").exists() {
        let raw = fs::read_to_string(folder.join("device-link"))?;
        assert!(super::LinkPreview::parse(&raw, "", false).is_err());
        let link = super::LinkPreview::parse(&raw, &fixed_pin, true)?;
        assert_eq!(link.address, format!("route://id/{}", text("id")));
        assert!(
            offline
                .login(&link.offer, &link.fingerprint, "", options())
                .is_err()
        );
        let request = device.login(&link.offer, &link.fingerprint, &link.address, options())?;
        request.cancel();
        assert!(
            device.login(&fixed, &fixed_pin, "", options()).is_err(),
            "an older invitation cannot replace a newer device QR"
        );
        println!("Reign device QR, foreign device rejection and rollback guard OK");
    }
    assert!(
        device.login(&offer, &pin, "", options()).is_err(),
        "a device must not silently change trust roots"
    );
    device.unpair()?;
    let device = super::Device::open(&root, client, vault.clone())?;
    let public = device.info()?.public;
    let (offer, pin) = invite(&folder, &public)?;
    let request = device.login(&offer, &pin, "", options())?;
    let info = device.info()?;
    assert!(info.online && info.address.starts_with("route://id/"));
    assert_eq!(info.address, request.address);
    request.cancel();
    assert!(request.approve("admin", "unused".into()).is_err());
    let device = super::Device::open(&root, client, vault.clone())?;
    assert_eq!(device.info()?.public, public);
    assert!(
        device
            .login("", "", "route://localhost:8788", options())
            .is_err()
    );
    let request = device.login("", "", &info.address, options())?;
    let account = request.approve("admin", env::var("RIME_TEST_ADMIN")?)?;
    account.remember(&root, vault.clone(), false)?;
    drop(account);
    let mark = || -> u64 {
        let entries = vault.0.lock().unwrap();
        let data = entries.values().find_map(|v| {
            let value: serde_json::Value = serde_json::from_slice(v).ok()?;
            value["link"]["mark"]["version"].as_u64()
        });
        data.unwrap()
    };
    let original = mark();
    transition("republish")?;
    let (account, enabled) = SyncConfig::restore(&root, client, vault.clone())?.unwrap();
    assert_eq!(original, mark(), "a paused account contacted the directory");
    assert!(!enabled);
    Remote::new(&account)?.catalog(0)?;
    assert!(
        mark() > original,
        "missing checkpoint after directory change"
    );
    let saved = mark();
    transition("republish")?;
    Remote::new(&account)?.catalog(0)?;
    assert!(mark() > saved, "live client skipped directory refresh");
    println!(
        "Fixed invitation, device isolation, permanent ID refresh and persisted checkpoints OK"
    );
    Ok(account)
}

#[test]
#[ignore = "run with scripts/test-reign.py and a disposable Reign instance"]
fn sync_across_devices() -> anyhow::Result<()> {
    let address = env::var("RIME_TEST_ROUTE")?;
    assert_eq!(Login::fingerprint(&address)?, env::var("RIME_TEST_PIN")?);
    assert!(Login::start(&address, &"0".repeat(64), "rime-desktop", options()).is_err());
    let request = direct("rime-desktop", false)?;
    assert!(
        request
            .permissions
            .iter()
            .all(|p| !p.contains("offline_access"))
    );
    let session = request.approve("admin", env::var("RIME_TEST_ADMIN")?)?;
    assert!(!session.renewable());
    assert!(request.approve("admin", "unused".into()).is_err());
    let local = tempfile::tempdir()?;
    assert!(
        session
            .remember(local.path(), Arc::new(MemoryVault::default()), true)
            .is_err()
    );
    let old = Remote::new(&session)?;
    session.logout()?;
    assert!(old.catalog(0).is_err());
    println!("Native Route fingerprint, one-shot consent, no-refresh session and revocation OK");
    let cfg = login("rime-desktop", "admin")?;
    let mobile = login("rime-android", "admin")?;
    let second = login("rime-ios", "member")?;
    let headset = paired()?;
    assert_eq!(cfg.partition, mobile.partition);
    assert_eq!(cfg.partition, headset.partition);
    assert_ne!(cfg.partition, second.partition);
    let root = tempfile::tempdir()?;
    let vault = Arc::new(MemoryVault::default());
    let local = root.path().join("a");
    let db = Library::open(&local)?;
    let restore = || SyncConfig::restore(&local, "rime-desktop", vault.clone());
    assert!(restore()?.is_none());
    // Restoring a local library backup does not restore a device-only key.
    db.db.execute(
        "INSERT INTO settings VALUES('reign-account-v1',?1)",
        [Uuid::new_v4().to_string()],
    )?;
    assert!(restore().is_err());
    cfg.remember(&local, vault.clone(), false)?;
    assert!(
        restore().is_err(),
        "second process must not rotate the same refresh token"
    );
    let marker: String = db.db.query_row(
        "SELECT val FROM settings WHERE key='reign-account-v1'",
        [],
        |r| r.get(0),
    )?;
    Uuid::parse_str(&marker)?;
    drop(cfg);
    let sealed = vault.0.lock().unwrap().remove(&marker).unwrap();
    assert!(restore().is_err());
    vault.0.lock().unwrap().insert(marker, sealed);
    let (paused, enabled) = restore()?.unwrap();
    assert!(!enabled);
    paused.remember(&local, vault.clone(), true)?;
    drop(paused);
    let (cfg, enabled) = restore()?.unwrap();
    assert!(enabled);
    drop(db);
    let remote = Remote::new(&cfg)?;
    // Loading the saved account does not re-authorize data for another subject.
    assert_eq!(cfg.partition, mobile.partition);

    let name = root.path().join("读完以后.txt");
    let text = "第一章 开端\n这里有一棵老树。\n第二章 海边\n月亮在天边。\n第三章 夜航\n".to_owned()
        + &"雨落下的时候，钟声刚刚响起。\n".repeat(65536);
    fs::write(&name, &text)?;
    let mut a = Library::open(root.path().join("a"))?;
    let mut b = Library::open(root.path().join("b"))?;
    let book = a.import(&name)?;
    let id = &book.id;
    let pos = |part| Location { part, offset: 0 };
    let catalog: Catalog = remote.catalog(0)?;
    assert!(catalog.items.is_empty(), "use a disposable empty library");
    let meta = Meta {
        id: id.clone(),
        title: book.title.clone(),
        format: book.format.clone(),
        bytes: book.bytes,
        parts: book.parts,
    };
    let register = || -> anyhow::Result<Upload> { remote.request("book.begin", &meta) };
    assert_eq!(register()?.offset, 0);
    let raw = &text.as_bytes()[..BLOCK];
    let (codec, wire) = encode(raw, true)?;
    let put = |checksum: &str| {
        let data = pack(
            &Header {
                block: Block {
                    book: id.clone(),
                    number: 0,
                },
                codec: codec.into(),
                sha256: checksum.into(),
            },
            &wire,
        )?;
        remote.raw("block.put", data)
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
    let got = b.sync(&mobile)?;
    assert_eq!(got.received_bytes, sent.sent_bytes);
    assert_eq!(got.downloaded, 1);
    assert_eq!(sha_file(&b.original(id)?)?, *id);
    assert_eq!(b.book(id)?.position, pos(1));
    assert_eq!(b.marks(id)?[0].label, "海边");
    b.save(id, pos(0))?;
    a.save(id, pos(2))?;
    a.toggle_mark(id, pos(1), "")?;
    a.sync(&cfg)?;
    assert_eq!(b.sync(&mobile)?.conflicts, 1);
    assert_eq!(b.book(id)?.conflict, Some(pos(2)));
    assert_eq!(b.book(id)?.position, pos(0));
    assert!(b.marks(id)?.is_empty());
    drop(b);
    let mut b = Library::open(root.path().join("b"))?;
    assert_eq!(b.book(id)?.conflict, Some(pos(2)));
    b.resolve(id, true)?;
    b.sync(&mobile)?;
    a.sync(&cfg)?;
    assert_eq!(a.book(id)?.position, pos(0));
    assert_eq!(a.book(id)?.revision, 3);
    assert_eq!(b.sync(&mobile)?.received_bytes, 0);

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
    let response: Reply = remote.change("progress.put", id, &lost)?;
    assert!(!response.conflict);
    let replay: Reply = remote.change("progress.put", id, &lost)?;
    assert_eq!(replay.head, response.head);
    let mut modified = lost.clone();
    modified.position = pos(0);
    assert!(
        remote
            .change::<Reply>("progress.put", id, &modified)
            .is_err()
    );
    let mut a = Library::open(root.path().join("a"))?;
    let latest = Location { part: 2, offset: 2 };
    a.record_position(id, latest, 0.19, true)?;
    a.toggle_mark(id, latest, "滚动位置")?;
    let recovery = a.sync(&cfg)?;
    assert_eq!((recovery.sent_bytes, recovery.conflicts), (0, 0));
    assert_eq!(a.book(id)?.revision, 5);
    assert!(!a.book(id)?.dirty);
    let refreshed = b.sync(&mobile)?;
    assert_eq!((refreshed.sent_bytes, refreshed.received_bytes), (0, 0));
    assert_eq!(b.book(id)?.position, latest);
    assert_eq!(b.marks(id)?[0].position, latest);
    // Displaying the synced anchor on a narrower screen must not publish
    // the local page boundary as a new remote reading position.
    let narrow = b.page(
        id,
        latest,
        crate::Layout {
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
    assert_eq!(b.sync(&mobile)?.received_bytes, comic.bytes);
    assert_eq!(sha_file(&b.original(&comic.id)?)?, comic.id);
    assert_eq!(b.book(&comic.id)?.revision, 1);
    assert_eq!(b.book(&comic.id)?.progress, 1. / 3.);
    b.save(&comic.id, pos(2))?;
    b.send_reading(&mobile, &comic.id)?;
    assert_eq!(a.sync(&cfg)?.received_bytes, 0);
    assert_eq!(a.book(&comic.id)?.position, pos(2));
    // Rename and position are independent. Keep bookmarks and do not re-upload
    // a byte of book content, including when restoring the same local copy.
    a.rename_book(id, "  清晨的海边  ")?;
    b.save(id, pos(1))?;
    b.sync(&mobile)?;
    assert_eq!(a.sync(&cfg)?.sent_bytes, 0);
    assert_eq!(a.book(id)?.position, pos(1));
    b.sync(&mobile)?;
    assert_eq!(b.book(id)?.title, "清晨的海边");
    assert_eq!(b.marks(id)?[0].position, latest);
    // Personal notes are independent of bookmarks, shelf names and progress.
    let range = crate::TextRange {
        start: pos(0),
        end: Location { part: 1, offset: 3 },
    };
    a.save_annotation(id, None, range, true, "等风来")?;
    let local = a.annotations(id)?.remove(0).entry;
    a.send_reading(&cfg, id)?;
    assert_eq!(b.sync(&mobile)?.received_bytes, 0);
    let got = b.annotations(id)?.remove(0);
    assert_eq!(got.entry, local);
    assert!(got.excerpt.contains("开端"));
    assert_eq!(b.marks(id)?.len(), 1);
    b.save_annotation(id, Some(&local.id), range, true, "新批注")?;
    a.save_annotation(id, Some(&local.id), range, false, "另一台的想法")?;
    a.sync(&cfg)?;
    b.sync(&mobile)?;
    a.sync(&cfg)?;
    let both = a.annotations(id)?;
    assert_eq!(both.len(), 2);
    for saved in both {
        a.save_annotation(id, Some(&saved.entry.id), range, false, "")?;
    }
    a.sync(&cfg)?;
    b.sync(&mobile)?;
    assert!(b.annotations(id)?.is_empty());
    assert_eq!(a.book(id)?.position, pos(1));
    // Exercise pagination without uploading any original books again.
    for i in 0..55 {
        b.save_annotation(id, None, range, i % 2 == 0, &format!("test {i}"))?;
    }
    assert_eq!(b.sync(&mobile)?.sent_bytes, 0);
    a.sync(&cfg)?;
    assert_eq!(a.annotations(id)?.len(), 55);
    // Read offline, mark the new position, then remove the book before
    // connecting. A different device must restore the latest local changes.
    b.save(id, pos(2))?;
    b.toggle_mark(id, pos(2), "离线书签")?;
    b.set_trashed(id, true)?;
    assert_eq!(b.sync(&mobile)?.sent_bytes, 0);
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
    c.sync(&headset)?;
    assert!(
        c.inventory()?
            .iter()
            .any(|book| book.id == *id && book.trashed && book.cloud_only)
    );
    assert!(!c.original(id)?.exists());
    c.set_trashed(id, false)?;
    assert_eq!(c.sync(&headset)?.downloaded, 1);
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
    assert_eq!(b.sync(&mobile)?.received_bytes, 0);
    assert!(!b.book(id)?.trashed);
    assert_eq!(b.book(id)?.position, pos(2));
    // A stale retry may never resurrect a deletion or overwrite a later name.
    a.sync(&cfg)?;
    b.rename_book(id, "先同步的标题")?;
    a.rename_book(id, "另一端的旧标题")?;
    b.sync(&mobile)?;
    assert_eq!(a.sync(&cfg)?.shelf_conflicts, 1);
    assert_eq!(a.book(id)?.title, "先同步的标题");
    c.set_trashed(id, true)?;
    b.set_trashed(id, true)?;
    b.sync(&mobile)?;
    b.set_trashed(id, false)?;
    b.sync(&mobile)?;
    assert_eq!(c.sync(&headset)?.shelf_conflicts, 1);
    assert!(!c.book(id)?.trashed);
    assert_eq!(c.sync(&headset)?.shelf_conflicts, 0);
    // An older client may have advanced its cursor past a deletion without
    // understanding the shelf metadata. An upgraded client must replay it.
    a.sync(&cfg)?;
    b.set_trashed(&comic.id, true)?;
    b.sync(&mobile)?;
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
    b.sync(&mobile)?;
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
    let removed: ShelfReply = remote.change("shelf.edit", id, &removal)?;
    assert!(!removed.conflict && removed.shelf.trashed);
    drop(b);
    a.sync(&cfg)?;
    assert!(a.book(id)?.trashed);
    let mut b = Library::open(root.path().join("b"))?;
    b.set_trashed(id, false)?;
    let undo = b.sync(&mobile)?;
    assert_eq!((undo.shelf_conflicts, undo.sent_bytes), (0, 0));
    a.sync(&cfg)?;
    assert!(!a.book(id)?.trashed);
    assert_eq!(a.book(id)?.mark_count, 2);
    let new_file = root.path().join("从未上传.txt");
    fs::write(&new_file, "丢弃的文件应留在本机")?;
    let unpublished = c.import(&new_file)?;
    c.set_trashed(&unpublished.id, true)?;
    assert_eq!(c.sync(&headset)?.uploaded, 0);
    b.sync(&mobile)?;
    assert_eq!(b.inventory()?.len(), 2);
    let other = Remote::new(&second)?;
    assert!(other.catalog(0)?.items.is_empty());
    let block = serde_json::to_vec(&Block {
        book: id.clone(),
        number: 0,
    })?;
    assert!(other.raw("block.get", block).is_err());
    assert!(a.sync(&second).is_err(), "cross-account uploads must fail");
    assert!(other.catalog(0)?.items.is_empty());
    // A full incompressible comic block plus its header must fit a Route request
    // AND response. This path is not exercised by a repetitive text fixture.
    let full: Vec<u8> = (0..BLOCK + 65537).map(|i| (i % 251) as u8).collect();
    let hash = digest(&full);
    let data = Meta {
        id: hash.clone(),
        title: "大图.cbz".into(),
        format: "cbz".into(),
        bytes: full.len() as u64,
        parts: 2,
    };
    let begin: Upload = other.request("book.begin", &data)?;
    assert!(!begin.ready);
    for (n, raw) in full.chunks(BLOCK).enumerate() {
        let header = Header {
            block: Block {
                book: hash.clone(),
                number: n as u64,
            },
            codec: "identity".into(),
            sha256: digest(raw),
        };
        let reply: Upload = serde_json::from_slice(&other.raw("block.put", pack(&header, raw)?)?)?;
        assert_eq!(reply.ready, n == 1);
    }
    let query = serde_json::to_vec(&Block {
        book: hash.clone(),
        number: 0,
    })?;
    let received = other.raw("block.get", query.clone())?;
    let (header, bytes) = rime_protocol::reign::unpack(&received)?;
    assert_eq!(header.codec, "identity");
    assert_eq!(bytes, &full[..BLOCK]);
    assert!(remote.raw("block.get", query).is_err());
    if env::var("RIME_TEST_LIFECYCLE").as_deref() == Ok("1") {
        let before = remote.catalog(0)?;
        transition("upgrade")?;
        let after = remote.catalog(0)?;
        assert_eq!(after.server, before.server);
        assert_eq!(after.items.len(), before.items.len());
        a.rename_book(id, "升级后保留的书名")?;
        a.sync(&cfg)?;
        transition("rollback")?;
        b.sync(&mobile)?;
        assert_eq!(b.book(id)?.title, "升级后保留的书名");
        let bytes = other.raw(
            "block.get",
            serde_json::to_vec(&Block {
                book: hash.clone(),
                number: 0,
            })?,
        )?;
        assert_eq!(rime_protocol::reign::unpack(&bytes)?.1, &full[..BLOCK]);
        println!(
            "Verified upgrade, new writes and rollback with current metadata and original bytes"
        );
    }
    let baseline = remote.catalog(0)?;
    let current = baseline
        .items
        .iter()
        .find(|item| item.meta.id == *id)
        .unwrap();
    let previous = a.book(id)?;
    transition("readonly")?;
    assert_eq!(remote.catalog(0)?.server, baseline.server);
    assert!(
        remote
            .change::<ShelfReply>(
                "shelf.edit",
                id,
                &ShelfEdit::Rename {
                    base: current.shelf.title_version,
                    title: "应拒绝的书名".into()
                }
            )
            .is_err()
    );
    transition("writable")?;
    transition("backup")?;
    a.rename_book(id, "备份后的新书名")?;
    a.save(id, pos(0))?;
    a.sync(&cfg)?;
    assert_eq!(a.book(id)?.title, "备份后的新书名");
    assert_eq!(a.book(id)?.position, pos(0));
    a.toggle_mark(id, pos(0), "恢复时保留本地书签")?;
    // A refresh changes the token while retaining the space and the current Route connection.
    cfg.inner
        .credentials
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .renew_at = std::time::Instant::now();
    assert_eq!(remote.catalog(0)?.items.len(), 2);
    cfg.logout()?;
    assert!(vault.0.lock().unwrap().is_empty());
    assert!(restore()?.is_none());
    assert!(a.sync(&cfg).is_err());
    assert!(remote.catalog(0).is_err());
    assert_eq!(b.sync(&mobile)?.sent_bytes, 0);
    let local_b = root.path().join("b");
    mobile.remember(&local_b, vault.clone(), false)?;
    mobile.forget()?;
    assert!(SyncConfig::restore(&local_b, "rime-android", vault.clone())?.is_none());
    mobile.remember(&local_b, vault.clone(), true)?;
    mobile
        .inner
        .credentials
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .saved
        .as_ref()
        .unwrap()
        .rotating()?;
    drop(mobile);
    assert!(SyncConfig::restore(&local_b, "rime-android", vault.clone()).is_err());
    assert!(vault.0.lock().unwrap().is_empty());
    second.logout()?;
    transition("restore")?;
    assert!(Remote::new(&headset).and_then(|r| r.catalog(0)).is_err());
    let restored = login("rime-desktop", "admin")?;
    let snapshot = Remote::new(&restored)?.catalog(0)?;
    assert_eq!(snapshot.server, baseline.server);
    assert_ne!(snapshot.snapshot, baseline.snapshot);
    assert!(a.send_reading(&restored, id).is_err());
    let resumed = a.sync(&restored)?;
    assert_eq!((resumed.sent_bytes, resumed.received_bytes), (0, 0));
    assert_eq!(a.book(id)?.title, previous.title);
    assert_eq!(a.book(id)?.position, previous.position);
    let mut fresh = Library::open(root.path().join("restored"))?;
    assert_eq!(fresh.sync(&restored)?.downloaded, 2);
    assert_eq!(sha_file(&fresh.original(id)?)?, *id);
    assert_eq!(sha_file(&fresh.original(&comic.id)?)?, comic.id);
    assert_eq!(fresh.book(id)?.title, previous.title);
    assert_eq!(fresh.book(id)?.position, previous.position);
    assert_eq!(fresh.annotations(id)?.len(), 55);
    assert!(
        fresh
            .marks(id)?
            .iter()
            .any(|m| m.label == "恢复时保留本地书签")
    );
    restored.logout()?;
    println!(
        "Verified read-only mode, recovery of both originals and metadata, revoked grants, refreshed cursors and pending local edits"
    );
    println!(
        "Verified {} bytes, resumed after {BLOCK}, sent {} bytes, recovered lost reply at rev 5",
        book.bytes, sent.sent_bytes
    );
    Ok(())
}

#[test]
#[ignore = "run with scripts/test-reign-migration.py against a stopped v2 fixture"]
fn read_migrated_library() -> anyhow::Result<()> {
    let old: serde_json::Value = serde_json::from_str(&env::var("RIME_TEST_LEGACY")?)?;
    let cfg = login("rime-desktop", "admin")?;
    let remote = Remote::new(&cfg)?;
    let catalog = remote.catalog(0)?;
    assert_eq!(catalog.server, old["server"]);
    assert_eq!(catalog.snapshot, old["snapshot"]);
    assert_eq!(catalog.items.len(), 3);
    for (i, item) in catalog.items.iter().enumerate() {
        assert_eq!(item.meta.id, old["ids"][i]);
        assert_eq!(item.cursor, i as i64 + 6);
        assert_eq!(item.shelf.trashed, i == 1);
        assert_eq!(item.ready, i == 0);
    }
    let id = &catalog.items[0].meta.id;
    let root = tempfile::tempdir()?;
    let mut db = Library::open(root.path())?;
    assert_eq!(db.sync(&cfg)?.downloaded, 1);
    assert_eq!(sha_file(&db.original(id)?)?, *id);
    assert_eq!(db.book(id)?.position, Location { part: 1, offset: 0 });
    assert_eq!(db.book(id)?.title, "旧书");
    assert_eq!(db.marks(id)?[0].label, "旧书签");
    assert_eq!(db.annotations(id)?[0].entry.note, "旧笔记");
    let p: Progress = serde_json::from_value(old["progress"].clone())?;
    let reply: Reply = remote.change("progress.put", id, &p)?;
    assert!(!reply.conflict);
    assert_eq!(reply.head.revision, 3);
    let meta = &catalog.items[2].meta;
    let start: Upload = remote.request("book.begin", meta)?;
    assert_eq!(start.offset, BLOCK as u64);
    let bytes = b"y";
    let packet = pack(
        &Header {
            block: Block {
                book: meta.id.clone(),
                number: 1,
            },
            codec: "identity".into(),
            sha256: digest(bytes),
        },
        bytes,
    )?;
    let ack: Upload = serde_json::from_slice(&remote.raw("block.put", packet)?)?;
    assert!(ack.ready);
    cfg.logout()?;
    Ok(())
}
