//! Blocking sync engine. Hosts run this on a worker, using a separate SQLite connection.
use crate::{Book, FIELDS, Library, read_book, sha_file};
use anyhow::{Context, Result, ensure};
use rime_protocol::*;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, Deserialize)]
pub struct SyncConfig {
    pub server: String,
    pub token: String,
}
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
struct Remote {
    base: String,
    auth: String,
    agent: ureq::Agent,
}
impl Remote {
    fn new(cfg: &SyncConfig) -> Result<Self> {
        let url = url::Url::parse(&cfg.server)?;
        ensure!(
            url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
            "请使用 HTTPS 或本机回环地址"
        );
        ensure!(
            url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "同步地址不能包含凭证、参数或片段"
        );
        ensure!(
            cfg.token.len() >= 32 && cfg.token.bytes().all(|b| b.is_ascii_graphic()),
            "令牌格式无效"
        );
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .max_redirects(0)
            .build();
        Ok(Self {
            base: format!("{}/v1/books", url.as_str().trim_end_matches('/')),
            auth: format!("Bearer {}", cfg.token),
            agent: config.into(),
        })
    }
    fn catalog(&self, after: i64) -> Result<Catalog> {
        let mut response = self
            .agent
            .get(format!("{}?after={after}", self.base))
            .header("authorization", &self.auth)
            .call()?;
        ensure!(response.status().is_success(), "服务端未返回书架");
        Ok(response.body_mut().read_json()?)
    }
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
        self.flush_progress(&remote, &self.book(id)?)?;
        self.push_marks(&remote, id)?;
        ensure!(
            !self.push_annotations(&remote, id, device.annotations)?,
            "本机批注已保留，升级同步服务后可同步"
        );
        Ok(())
    }
    /// An offline reader can move a book to the trash straight after reading.
    /// Push outstanding records for those known originals, without registering
    /// a discarded import or sending its contents to the server.
    fn sync_books(&self) -> Result<Vec<(Book, bool)>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {FIELDS}, u.book IS NOT NULL AS known FROM books
             LEFT JOIN uploaded u ON u.book=books.id
             WHERE NOT EXISTS(SELECT 1 FROM shelf WHERE book=books.id AND trashed)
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
                "这个书库已关联其他服务器，请使用独立数据目录"
            );
        } else {
            self.db.execute(
                "INSERT INTO settings(key,val) VALUES('binding',?)",
                [&binding],
            )?;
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
                let up: Upload = remote
                    .agent
                    .post(&remote.base)
                    .header("authorization", &remote.auth)
                    .send_json(&meta)?
                    .body_mut()
                    .read_json()?;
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
            ensure!(page.server == first.server, "服务端身份已改变");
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
            let mut response = remote
                .agent
                .put(format!("{}/{id}/shelf", remote.base))
                .header("authorization", &remote.auth)
                .config()
                .http_status_as_error(false)
                .build()
                .send_json(&edit)?;
            let status = response.status().as_u16();
            ensure!(matches!(status, 200 | 409), "书架修改未被接受 ({status})");
            let current: ShelfState = response.body_mut().read_json()?;
            // On success, replay a newer local change against the acknowledged
            // version. A conflicting edit from a different client still wins.
            let sent = if status == 409 { &desired } else { &edit };
            self.merge_shelf(&id, &current, None, Some(sent))?;
            needs_followup |= status == 200 && desired != edit;
            report.shelf_conflicts += u32::from(status == 409);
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
            let up: Upload = r
                .agent
                .put(format!("{}/{}/blocks/{n}", r.base, m.id))
                .header("authorization", &r.auth)
                .header("x-codec", codec)
                .header("x-sha256", digest(&raw))
                .send(&wire)?
                .body_mut()
                .read_json()?;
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
            let mut res = r
                .agent
                .get(format!("{}/{}/blocks/{n}", r.base, m.id))
                .header("authorization", &r.auth)
                .call()?;
            let wire = res
                .body_mut()
                .with_config()
                .limit(BLOCK as u64)
                .read_to_vec()?;
            let field = |key: &str| {
                res.headers()
                    .get(key)
                    .and_then(|s| s.to_str().ok())
                    .context("缺少数据块头")
            };
            let raw = decode(field("x-codec")?, &wire, len, field("x-sha256")?)?;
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
        let mut res = r
            .agent
            .put(format!("{}/{id}/progress", r.base))
            .header("authorization", &r.auth)
            .config()
            .http_status_as_error(false)
            .build()
            .send_json(&p)?;
        ensure!(
            matches!(res.status().as_u16(), 200 | 409),
            "服务端拒绝进度更新 ({})",
            res.status()
        );
        let reply: Reply = res.body_mut().read_json()?;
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
        for m in edits {
            let res = r
                .agent
                .put(format!("{}/{id}/marks", r.base))
                .header("authorization", &r.auth)
                .send_json(&m)?;
            ensure!(res.status().as_u16() == 204, "书签提交失败");
            self.db.execute(
                "UPDATE marks SET dirty=0 WHERE id=? AND deleted=?",
                params![m.id, m.deleted],
            )?;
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
            let response = r
                .agent
                .put(format!("{}/{id}/annotations", r.base))
                .header("authorization", &r.auth)
                .send_json(&edits)?;
            ensure!(response.status().as_u16() == 204, "批注提交失败");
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
            let batch: Vec<Annotation> = r
                .agent
                .get(format!("{}/{}/annotations?after={after}", r.base, meta.id))
                .header("authorization", &r.auth)
                .call()?
                .body_mut()
                .read_json()?;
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
        let marks: Vec<Mark> = r
            .agent
            .get(format!("{}/{id}/marks", r.base))
            .header("authorization", &r.auth)
            .call()?
            .body_mut()
            .read_json()?;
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
