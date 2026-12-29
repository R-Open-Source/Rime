//! Blocking sync engine. Hosts run this on a worker, using a separate SQLite connection.
use crate::reign::{Remote, SyncConfig};
use crate::{Book, FIELDS, Library, read_book, sha_file};
use anyhow::{Context, Result, ensure};
use rime_protocol::reign::{Block, Header, ShelfReply, pack, unpack};
use rime_protocol::*;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
};
use uuid::Uuid;

#[derive(Default, Debug, Serialize)]
pub struct SyncReport {
    pub uploaded: u32,
    pub downloaded: u32,
    pub conflicts: u32,
    pub shelf_conflicts: u32,
    pub annotations_pending: bool,
    pub sent_bytes: u64,
    pub received_bytes: u64,
}
impl Library {
    fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT val FROM settings WHERE key=?", [key], |r| r.get(0))
            .optional()?)
    }
    /// Push only. Never move the current viewport to another device's position.
    pub fn send_reading(&mut self, cfg: &SyncConfig, id: &str) -> Result<()> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join("sync.lock"))?;
        lock.try_lock().context("正在同步")?;
        let remote = Remote::new(cfg)?;
        let binding = self.setting("binding")?.context("请先同步书架")?;
        ensure!(
            binding.starts_with(&format!("{}#", remote.base)),
            "书库地址不符"
        );
        let device = remote.catalog(i64::MAX)?;
        ensure!(
            binding == format!("{}#{}", remote.base, device.server),
            "服务器已改变"
        );
        ensure!(
            self.setting("reign_snapshot")?.as_deref() == Some(device.snapshot.as_str()),
            "服务端已恢复备份，请先同步书架"
        );
        self.flush_progress(&remote, &self.book(id)?)?;
        self.push_marks(&remote, id)?;
        ensure!(
            !self.push_annotations(&remote, id, device.annotations)?,
            "本机批注已保留，升级同步服务后可同步"
        );
        Ok(())
    }
    /// Skip fully acknowledged books. A large unchanged shelf needs no per-book requests.
    /// An offline reader can move a book to the trash straight after reading.
    /// Push outstanding records for those known originals, without registering
    /// a discarded import or sending its contents to the server.
    fn sync_books(&self) -> Result<Vec<(Book, bool)>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {FIELDS}, u.book IS NOT NULL AS known FROM books
             LEFT JOIN uploaded u ON u.book=books.id
             WHERE (u.book IS NULL AND NOT EXISTS(SELECT 1 FROM shelf WHERE book=books.id AND trashed))
                OR (u.book IS NOT NULL AND
                    (books.dirty OR EXISTS(SELECT 1 FROM marks WHERE book=books.id AND dirty)
                     OR EXISTS(SELECT 1 FROM annotations WHERE book=books.id AND dirty)
                     OR EXISTS(SELECT 1 FROM outbox WHERE book=books.id)))
             ORDER BY books.touched DESC, books.rowid DESC"
        ))?;
        Ok(query
            .query_map([], |row| Ok((read_book(row)?, row.get("known")?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Reign revokes the old grants on restore. After a new login and sync
    /// consent, reconcile the restored catalog before trusting any old cursor
    /// or replaying an outbox. Do not hold a write transaction over the network.
    fn reconcile_snapshot(&mut self, remote: &Remote, source: &Catalog) -> Result<bool> {
        Uuid::parse_str(&source.snapshot)?;
        match self.setting("reign_snapshot")? {
            Some(id) if id == source.snapshot => return Ok(false),
            None => {
                self.db.execute(
                    "INSERT INTO settings VALUES('reign_snapshot',?)",
                    [&source.snapshot],
                )?;
                return Ok(false);
            }
            _ => {}
        }
        self.db.execute_batch("DROP TABLE IF EXISTS temp.restored;
            CREATE TEMP TABLE restored(id TEXT PRIMARY KEY, ready INTEGER NOT NULL, trashed INTEGER NOT NULL,
                title TEXT, title_version INTEGER NOT NULL, trash_version INTEGER NOT NULL, part INTEGER NOT NULL,
                off INTEGER NOT NULL, revision INTEGER NOT NULL);")?;
        let mut cursor = 0;
        loop {
            let page = remote.catalog(cursor)?;
            ensure!(
                page.server == source.server && page.snapshot == source.snapshot,
                "同步时服务端已改变，请重试"
            );
            let tx = self.db.transaction()?;
            for entry in &page.items {
                ensure!(
                    entry.meta.valid() && entry.cursor > cursor && entry.shelf.valid(),
                    "恢复的远端书目无效"
                );
                ensure!(
                    entry.head.position.part < entry.meta.parts
                        && entry.head.position.offset <= 65536
                        && entry.head.revision >= 0,
                    "恢复的阅读进度无效"
                );
                tx.execute(
                    "INSERT OR REPLACE INTO restored VALUES(?,?,?,?,?,?,?,?,?)",
                    params![
                        entry.meta.id,
                        entry.ready,
                        entry.shelf.trashed,
                        entry.shelf.title,
                        entry.shelf.title_version,
                        entry.shelf.trash_version,
                        entry.head.position.part,
                        entry.head.position.offset,
                        entry.head.revision
                    ],
                )?;
                cursor = entry.cursor;
            }
            tx.commit()?;
            if page.items.len() < PAGE_SIZE as usize {
                break;
            }
        }
        self.apply_snapshot(&source.snapshot)?;
        Ok(true)
    }

    fn apply_snapshot(&mut self, snapshot: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        // Acknowledged titles, trash and progress follow the restored backup.
        // Retain actual local edits and resubmit live marks and annotations by
        // immutable ID. Acknowledged, obsolete tombstones must not delete them.
        tx.execute_batch("
            DELETE FROM settings WHERE key IN ('shelf_cursor','cursor','annotations_ready');
            DELETE FROM outbox;
            DELETE FROM shelf_outbox;
            DELETE FROM uploaded WHERE book NOT IN (SELECT id FROM restored WHERE ready OR trashed);
            DELETE FROM shelf WHERE book NOT IN (SELECT id FROM books) AND book NOT IN (SELECT id FROM restored);
            UPDATE shelf SET title=CASE WHEN title_dirty THEN shelf.title ELSE r.title END,
                title_version=r.title_version, trash_version=r.trash_version,
                trashed=CASE WHEN trash_dirty THEN shelf.trashed ELSE r.trashed END,
                remote_meta=CASE WHEN r.trashed THEN remote_meta END
                FROM restored AS r WHERE shelf.book=r.id;
            UPDATE shelf SET title_version=0, trash_version=0, remote_meta=NULL,
                title_dirty=title IS NOT NULL WHERE book NOT IN (SELECT id FROM restored);
            DELETE FROM views WHERE book IN (SELECT id FROM restored) AND
                book IN (SELECT id FROM books WHERE NOT dirty AND remote_part IS NULL);
            UPDATE books SET part=r.part,off=r.off,revision=CASE WHEN r.revision>0 THEN r.revision-1 ELSE 0 END
                FROM restored AS r WHERE books.id=r.id AND NOT dirty AND remote_part IS NULL;
            UPDATE books SET revision=0, seq=seq+1, dirty=1,remote_part=NULL,remote_off=NULL
                WHERE remote_part IS NOT NULL OR dirty OR (id NOT IN (SELECT id FROM restored) AND revision>0);
            DELETE FROM marks WHERE deleted AND NOT dirty;
            DELETE FROM annotations WHERE deleted AND NOT dirty;
            UPDATE marks SET dirty=1 WHERE NOT deleted;
            UPDATE annotations SET dirty=1 WHERE NOT deleted;
            DROP TABLE temp.restored;")?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES('reign_snapshot',?)",
            [snapshot],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn sync(&mut self, cfg: &SyncConfig) -> Result<SyncReport> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join("sync.lock"))?;
        lock.try_lock().context("正在同步")?;
        let remote = Remote::new(cfg)?;
        let mut report = SyncReport::default();
        let first = remote.catalog(i64::MAX)?;
        // Older clients skipped entries from the trash while advancing their
        // original cursor. Replay metadata once on upgrade, reusing local files.
        let cursor_key = if first.shelf_edits {
            "shelf_cursor"
        } else {
            "cursor"
        };
        let mut cursor = self
            .setting(cursor_key)?
            .unwrap_or_else(|| "0".into())
            .parse::<i64>()?;
        // Replay metadata once if an earlier client has advanced past annotations.
        if first.annotations && self.setting("annotations_ready")?.is_none() {
            cursor = 0;
        }
        Uuid::parse_str(&first.server)?;
        let binding = format!("{}#{}", remote.base, first.server);
        if let Some(old) = self.setting("binding")? {
            ensure!(
                old == binding,
                "这个书库已关联其他账号或服务，请先切换回原账号，未上传本地书籍"
            );
        } else {
            self.db.execute(
                "INSERT INTO settings(key,val) VALUES('binding',?)",
                [&binding],
            )?;
        }
        if self.reconcile_snapshot(&remote, &first)? {
            cursor = 0;
        }
        let pending = self.pending_shelf()?;
        ensure!(
            first.shelf_edits || pending.is_empty(),
            "请升级 Rime 同步服务以同步书名和最近删除，本机修改已保留"
        );
        let mut uploads = Vec::new();
        // Register originals and send small records before transferring any large files.
        for (b, uploaded) in self.sync_books()? {
            if !uploaded {
                let meta = Meta {
                    id: b.id.clone(),
                    bytes: b.bytes,
                    parts: b.parts,
                    format: b.format.clone(),
                    // The immutable name is needed to recognize a title page.
                    // A display override travels separately in the shelf edit.
                    title: self.db.query_row(
                        "SELECT title FROM books WHERE id=?",
                        [&b.id],
                        |row| row.get(0),
                    )?,
                };
                ensure!(meta.valid(), "文件信息不符合传输约定");
                let up: Upload = remote.request("book.begin", &meta)?;
                if up.ready {
                    self.record_uploaded(&b.id)?;
                } else {
                    uploads.push((meta, up.offset));
                }
            }
            self.flush_progress(&remote, &b)?;
            self.push_marks(&remote, &b.id)?;
            report.annotations_pending |=
                self.push_annotations(&remote, &b.id, first.annotations)?;
        }
        if self.push_shelf(&remote, pending, &mut report)? {
            self.push_shelf(&remote, self.pending_shelf()?, &mut report)?;
        }
        for (meta, offset) in uploads {
            self.upload(&remote, &meta, offset, &mut report)?;
        }
        loop {
            let page = remote.catalog(cursor)?;
            ensure!(
                page.server == first.server && page.snapshot == first.snapshot,
                "服务端身份或备份已改变"
            );
            for entry in &page.items {
                ensure!(
                    entry.meta.valid() && entry.cursor > cursor,
                    "无效的远端书目"
                );
                let id = &entry.meta.id;
                ensure!(entry.shelf.valid(), "服务器返回的书架信息无效");
                if entry.shelf.trashed {
                    self.merge_shelf(id, &entry.shelf, Some(&entry.meta), None)?;
                } else if entry.ready {
                    if !self.original(id)?.exists() || self.book(id).is_err() {
                        self.download(&remote, &entry.meta, &mut report)?;
                    }
                    // Keep the remote trash entry visible until a restored
                    // original has arrived and passed its integrity check.
                    self.merge_shelf(id, &entry.shelf, Some(&entry.meta), None)?;
                    self.record_uploaded(id)?;
                    self.pull_state(&remote, entry)?;
                    if first.annotations && !matches!(entry.meta.format.as_str(), "cbz" | "zip") {
                        self.pull_annotations(&remote, &entry.meta)?;
                    }
                }
                self.db.execute(
                    "INSERT OR REPLACE INTO settings(key,val) VALUES(?,?)",
                    params![cursor_key, entry.cursor.to_string()],
                )?;
                cursor = entry.cursor;
            }
            if page.items.len() < PAGE_SIZE as usize {
                break;
            }
        }
        if first.annotations {
            self.db.execute(
                "INSERT OR IGNORE INTO settings(key,val) VALUES('annotations_ready','1')",
                [],
            )?;
        }
        report.conflicts = self.db.query_row(
            "SELECT count(*) FROM books WHERE remote_part IS NOT NULL
             AND NOT EXISTS(SELECT 1 FROM shelf WHERE shelf.book=books.id AND trashed)",
            [],
            |r| r.get(0),
        )?;
        Ok(report)
    }
    fn push_shelf(
        &self,
        remote: &Remote,
        pending: Vec<(String, ShelfEdit)>,
        report: &mut SyncReport,
    ) -> Result<bool> {
        let mut needs_followup = false;
        for (id, desired) in pending {
            let edit = self.freeze_shelf(&id, &desired)?;
            let ShelfReply {
                shelf: current,
                conflict,
            } = remote.change("shelf.edit", &id, &edit)?;
            // On success, replay a newer local change against the acknowledged
            // version. A conflicting edit from a different client still wins.
            let sent = if conflict { &desired } else { &edit };
            self.merge_shelf(&id, &current, None, Some(sent))?;
            needs_followup |= !conflict && desired != edit;
            report.shelf_conflicts += u32::from(conflict);
        }
        Ok(needs_followup)
    }
    fn record_uploaded(&self, id: &str) -> Result<()> {
        self.db
            .execute("INSERT OR IGNORE INTO uploaded(book) VALUES(?)", [id])?;
        Ok(())
    }
    fn flush_progress(&mut self, remote: &Remote, book: &Book) -> Result<()> {
        self.push_head(remote, book)?;
        // A lost response leaves an older, idempotent operation in the outbox.
        // Once acknowledged, send any newer offline position during this same sync.
        if book.dirty {
            let current = self.book(&book.id)?;
            if current.dirty && current.conflict.is_none() {
                self.push_head(remote, &current)?;
            }
        }
        Ok(())
    }
    fn upload(&self, r: &Remote, m: &Meta, start: u64, report: &mut SyncReport) -> Result<()> {
        ensure!(
            start < m.bytes && start.is_multiple_of(BLOCK as u64),
            "无效续传位置"
        );
        let mut src = File::open(self.original(&m.id)?)?;
        src.seek(SeekFrom::Start(start))?;
        let mut n = start / BLOCK as u64;
        while let Some(len) = m.block_len(n) {
            let mut raw = vec![0u8; len];
            src.read_exact(&mut raw)?;
            let (codec, wire) = encode(&raw, m.format == "txt")?;
            let message = pack(
                &Header {
                    block: Block {
                        book: m.id.clone(),
                        number: n,
                    },
                    codec: codec.to_owned(),
                    sha256: digest(&raw),
                },
                &wire,
            )?;
            let up: Upload = serde_json::from_slice(&r.raw("block.put", message)?)?;
            report.sent_bytes += wire.len() as u64;
            if up.ready && up.offset == m.bytes {
                break;
            }
            ensure!(
                up.offset == (n + 1) * BLOCK as u64 && up.offset < m.bytes,
                "分块进度不符"
            );
            n += 1;
        }
        self.record_uploaded(&m.id)?;
        report.uploaded += 1;
        Ok(())
    }
    fn download(&mut self, r: &Remote, m: &Meta, report: &mut SyncReport) -> Result<()> {
        let path = self.root.join("incoming").join(format!("{}.part", m.id));
        let mut f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)?;
        let mut n = f.metadata()?.len().min(m.bytes) / (BLOCK as u64);
        let offset = n * BLOCK as u64;
        f.set_len(offset)?;
        f.seek(SeekFrom::Start(offset))?;
        while let Some(len) = m.block_len(n) {
            let block = Block {
                book: m.id.clone(),
                number: n,
            };
            let packet = r.raw("block.get", serde_json::to_vec(&block)?)?;
            let (header, wire) = unpack(&packet)?;
            ensure!(header.block == block, "分块与请求不符");
            let raw = decode(&header.codec, wire, len, &header.sha256)?;
            report.received_bytes += wire.len() as u64;
            f.write_all(&raw)?;
            f.sync_data()?;
            n += 1;
        }
        drop(f);
        if sha_file(&path)? != m.id {
            fs::remove_file(path)?;
            anyhow::bail!("原件校验失败");
        }
        let b = self.adopt(&m.id, &m.title, &m.format, &path)?;
        ensure!(b.parts == m.parts, "客户端解析规则不匹配");
        report.downloaded += 1;
        Ok(())
    }
    fn push_head(&mut self, r: &Remote, b: &Book) -> Result<()> {
        if b.conflict.is_some() {
            return Ok(());
        }
        let device = self.setting("device")?.context("本机缺少设备编号")?;
        let id = &b.id;
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let saved: Option<String> = tx
            .query_row("SELECT payload FROM outbox WHERE book=?", [id], |row| {
                row.get(0)
            })
            .optional()?;
        let p: Progress = if let Some(s) = saved {
            serde_json::from_str(&s)?
        } else {
            let row:Option<Progress>=tx.query_row("SELECT seq,revision,part,off FROM books WHERE id=? AND dirty AND remote_part IS NULL",[id],|v|Ok(Progress{seq:v.get(0)?,device,op:Uuid::new_v4().to_string(),base:v.get(1)?,position:Location{part:v.get(2)?,offset:v.get(3)?}})).optional()?;
            let Some(p) = row else { return Ok(()) };
            tx.execute(
                "INSERT INTO outbox(book,payload) VALUES(?,?)",
                params![id, serde_json::to_string(&p)?],
            )?;
            p
        };
        tx.commit()?;
        let reply: Reply = r.change("progress.put", id, &p)?;
        self.validate(id, reply.head.position)?;
        let tx = self.db.transaction()?;
        let remote = reply.conflict.then_some(reply.head.position);
        tx.execute(
            "UPDATE books SET revision=?,dirty=(seq<>?),remote_part=?,remote_off=? WHERE id=?",
            params![
                reply.head.revision,
                p.seq,
                remote.map(|v| v.part),
                remote.map(|v| v.offset),
                id
            ],
        )?;
        tx.execute("DELETE FROM outbox WHERE book=?", [id])?;
        tx.commit()?;
        Ok(())
    }
    fn push_marks(&self, r: &Remote, id: &str) -> Result<()> {
        let mut q = self
            .db
            .prepare("SELECT id,part,off,label,deleted FROM marks WHERE book=? AND dirty")?;
        let edits = q
            .query_map([id], |row| {
                Ok(Mark {
                    id: row.get(0)?,
                    position: Location {
                        part: row.get(1)?,
                        offset: row.get(2)?,
                    },
                    label: row.get(3)?,
                    deleted: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for batch in edits.chunks(PAGE_SIZE as usize) {
            r.change::<()>("marks.put", id, batch)?;
            for m in batch {
                self.db.execute(
                    "UPDATE marks SET dirty=0 WHERE id=? AND deleted=?",
                    params![m.id, m.deleted],
                )?;
            }
        }
        Ok(())
    }
    fn push_annotations(&mut self, r: &Remote, id: &str, supported: bool) -> Result<bool> {
        if !supported {
            return Ok(self
                .db
                .prepare("SELECT 1 FROM annotations WHERE book=? AND dirty")?
                .exists([id])?);
        }
        loop {
            let edits = {
                let mut q=self.db.prepare("SELECT payload FROM annotations WHERE book=? AND dirty ORDER BY deleted,id LIMIT ?")?;
                let mut rows = q.query(params![id, PAGE_SIZE])?;
                let mut batch = Vec::<Annotation>::new();
                while let Some(row) = rows.next()? {
                    batch.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
                }
                batch
            };
            if edits.is_empty() {
                break;
            }
            r.change::<()>("notes.put", id, &edits)?;
            let tx = self.db.transaction()?;
            for a in edits {
                // A local delete during this request still needs to be sent.
                tx.execute(
                    "UPDATE annotations SET dirty=0 WHERE book=? AND id=? AND deleted=?",
                    params![id, a.id, a.deleted],
                )?;
            }
            tx.commit()?;
        }
        Ok(false)
    }

    fn pull_annotations(&mut self, r: &Remote, meta: &Meta) -> Result<()> {
        let mut after = String::new();
        loop {
            let batch: Vec<Annotation> = r.change("notes.list", &meta.id, &after)?;
            ensure!(batch.len() <= PAGE_SIZE as usize, "批注分页过大");
            for a in &batch {
                ensure!(
                    a.id > after && Uuid::parse_str(&a.id).is_ok(),
                    "无效的批注顺序"
                );
                after.clone_from(&a.id);
            }
            let last = batch.len() < PAGE_SIZE as usize;
            self.merge_annotations(&meta.id, meta.parts, batch)?;
            if last {
                break;
            }
        }
        Ok(())
    }
    fn pull_state(&mut self, r: &Remote, item: &Item) -> Result<()> {
        let id = &item.meta.id;
        let mut after = String::new();
        let mut marks = Vec::<Mark>::new();
        loop {
            let batch: Vec<Mark> = r.change("marks.list", id, &after)?;
            ensure!(batch.len() <= PAGE_SIZE as usize, "书签分页过大");
            for mark in &batch {
                ensure!(
                    mark.id > after && Uuid::parse_str(&mark.id).is_ok() && mark.label.len() <= 512,
                    "书签信息无效"
                );
                after.clone_from(&mark.id);
            }
            let last = batch.len() < PAGE_SIZE as usize;
            marks.extend(batch);
            if last {
                break;
            }
        }
        let head = &item.head;
        self.validate(id, head.position)?;
        for mark in &marks {
            self.validate(id, mark.position)?;
        }
        let before = self.book(id)?;
        let fraction = if !before.comic()
            && !before.dirty
            && before.conflict.is_none()
            && before.revision < head.revision
        {
            Some(
                self.page(id, head.position, crate::Layout::default())?
                    .fraction,
            )
        } else {
            None
        };
        let tx = self.db.transaction()?;
        // Never rebase an unsent or disputed position when refreshing the shelf.
        let advanced = tx.execute(
            "UPDATE books SET part=?1,off=?2,revision=?3,touched=unixepoch('subsec')
            WHERE id=?4 AND NOT dirty AND remote_part IS NULL AND revision<?3",
            params![head.position.part, head.position.offset, head.revision, id],
        )?;
        if advanced > 0
            && let Some(fraction) = fraction
        {
            tx.execute(
                "INSERT OR REPLACE INTO views(book,part,off,fraction) VALUES(?,?,?,?)",
                params![id, head.position.part, head.position.offset, fraction],
            )?;
        }
        tx.execute("UPDATE books SET remote_part=?1,remote_off=?2,revision=?3 WHERE id=?4 AND remote_part IS NOT NULL AND revision<?3",
            params![head.position.part,head.position.offset,head.revision,id])?;
        for m in marks {
            tx.execute("INSERT INTO marks(id,book,part,off,label,deleted,dirty) VALUES(?,?,?,?,?,?,0)
                ON CONFLICT(id) DO UPDATE SET deleted=1,dirty=0 WHERE marks.book=excluded.book AND excluded.deleted",params![m.id,id,m.position.part,m.position.offset,m.label,m.deleted])?;
        }
        tx.commit()?;
        Ok(())
    }
}
