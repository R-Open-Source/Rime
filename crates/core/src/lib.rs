//! Local-first library. Every title is identified by the digest of its original file.
mod annotations;
pub use annotations::{Passage, SavedAnnotation, SearchPage};
pub use rime_protocol::{Annotation, TextRange};
mod formats;
mod outline;
pub use outline::Outline;
mod pages;
#[cfg(feature = "online")]
mod reign;
mod shelf;
#[cfg(feature = "online")]
mod sync;
#[cfg(not(target_os = "ios"))]
pub mod updates;
use anyhow::{Context, Result, ensure};
pub use pages::{Layout, Page};
#[cfg(feature = "online")]
pub use reign::{Device, DeviceInfo, LinkPreview, Login, LoginOptions, SyncConfig, Vault};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
#[cfg(feature = "online")]
pub use sync::SyncReport;
use uuid::Uuid;

pub use rime_protocol::{BLOCK, Location, valid_title};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub trashed: bool,
    #[serde(default)]
    pub cloud_only: bool,
    pub format: String,
    pub bytes: u64,
    pub parts: u32,
    pub position: Location,
    pub revision: i64,
    pub dirty: bool,
    pub progress: f32,
    pub mark_count: u32,
    pub section: String,
    pub conflict: Option<Location>,
}
impl Book {
    pub fn comic(&self) -> bool {
        matches!(self.format.as_str(), "cbz" | "zip")
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: String,
    pub position: Location,
    pub label: String,
}

pub struct Library {
    db: Connection,
    root: PathBuf,
}
const FIELDS: &str = "id,COALESCE((SELECT title FROM shelf WHERE book=books.id),title),format,bytes,parts,part,off,revision,dirty,remote_part,remote_off,
 (SELECT count(*) FROM marks WHERE book=books.id AND NOT deleted),
 (SELECT label FROM sections WHERE book=books.id AND n=books.part),
 (SELECT fraction FROM views WHERE book=books.id AND part=books.part AND off=books.off),
 EXISTS(SELECT 1 FROM shelf WHERE book=books.id AND trashed)";
fn read_book(r: &rusqlite::Row<'_>) -> rusqlite::Result<Book> {
    let other: Option<u32> = r.get(9)?;
    let format: String = r.get(2)?;
    let part: u32 = r.get(5)?;
    let parts: u32 = r.get(4)?;
    let dirty: bool = r.get(8)?;
    let revision: i64 = r.get(7)?;
    let progress = if revision == 0 && !dirty {
        0.
    } else {
        r.get::<_, Option<f32>>(13)?.unwrap_or_else(|| {
            let displayed = u32::from(matches!(format.as_str(), "cbz" | "zip"));
            (part + displayed) as f32 / parts.max(1) as f32
        })
    };
    Ok(Book {
        id: r.get(0)?,
        title: r.get(1)?,
        trashed: r.get(14)?,
        cloud_only: false,
        format,
        bytes: r.get::<_, i64>(3)? as u64,
        parts,
        position: Location {
            part,
            offset: r.get(6)?,
        },
        revision,
        dirty,
        progress,
        mark_count: r.get(11)?,
        section: r.get(12)?,
        conflict: other.map(|part| Location {
            part,
            offset: r.get(10).unwrap_or(0),
        }),
    })
}

impl Library {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        for dir in ["originals", "cache", "incoming"] {
            fs::create_dir_all(root.join(dir))?;
        }
        let db = Connection::open(root.join("library.sqlite3"))?;
        db.busy_timeout(Duration::from_secs(10))?;
        db.execute_batch(include_str!("schema.sql"))?;
        db.execute(
            "INSERT OR IGNORE INTO settings(key,val) VALUES('device',?)",
            [Uuid::new_v4().to_string()],
        )?;
        Ok(Self { db, root })
    }
    pub fn books(&self) -> Result<Vec<Book>> {
        let mut q = self.db.prepare(&format!(
            "SELECT {FIELDS} FROM books WHERE NOT EXISTS(SELECT 1 FROM shelf WHERE book=books.id AND trashed) ORDER BY touched DESC,rowid DESC"
        ))?;
        Ok(q.query_map([], read_book)?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn book(&self, id: &str) -> Result<Book> {
        Ok(self.db.query_row(
            &format!("SELECT {FIELDS} FROM books WHERE id=?"),
            [id],
            read_book,
        )?)
    }
    pub fn cover(&self, b: &Book) -> Result<Option<Vec<u8>>> {
        if b.comic() {
            let page = self.page(&b.id, Location::default(), Layout::default())?;
            return Ok(Some(fs::read(page.image.context("没有漫画封面")?)?));
        }
        if b.format == "epub" {
            return Ok(formats::epub_cover(&self.original(&b.id)?).ok());
        }
        Ok(None)
    }
    pub fn original(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效的图书标识"
        );
        Ok(self.root.join("originals").join(id))
    }
    pub fn import(&mut self, path: impl AsRef<Path>) -> Result<Book> {
        let path = path.as_ref();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        ensure!(
            matches!(ext.as_str(), "txt" | "epub" | "cbz" | "zip"),
            "请选择 TXT、EPUB、CBZ 或图片 ZIP"
        );
        let title = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .take(250)
            .collect::<String>();
        let mut src = File::open(path)?;
        ensure!(src.metadata()?.is_file(), "请选择普通文件");
        let mut temp = tempfile::NamedTempFile::new_in(self.root.join("incoming"))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0; BLOCK];
        loop {
            let count = src.read(&mut buf)?;
            if count == 0 {
                break;
            }
            temp.write_all(&buf[..count])?;
            hasher.update(&buf[..count]);
        }
        temp.as_file().sync_all()?;
        let id = format!("{:x}", hasher.finalize());
        let book = self.adopt(&id, &title, &ext, temp.path())?;
        if book.trashed {
            self.set_trashed(&id, false)?;
            return self.book(&id);
        }
        Ok(book)
    }
    fn adopt(&mut self, id: &str, title: &str, ext: &str, path: &Path) -> Result<Book> {
        let target = self.original(id)?;
        let bytes = path.metadata()?.len();
        ensure!(bytes > 0, "空文件");
        if self
            .db
            .query_row("SELECT 1 FROM books WHERE id=?", [id], |r| {
                r.get::<_, i32>(0)
            })
            .optional()?
            .is_some()
        {
            if !target.exists() {
                fs::rename(path, target)?;
            }
            return self.book(id);
        }
        // Keep parsing and archive I/O out of the database's main write transaction.
        self.db.execute_batch("DROP TABLE IF EXISTS temp.staging; CREATE TEMP TABLE staging(n INTEGER PRIMARY KEY,label TEXT,body TEXT,entry INTEGER);")?;
        let mut count = 0u32;
        {
            let mut insert = self.db.prepare("INSERT INTO staging VALUES(?,?,?,?)")?;
            formats::index(path, ext, |p| {
                insert.execute(params![count, p.label, p.text, p.entry])?;
                count += 1;
                Ok(())
            })
            .context("无法解析书籍")?;
        }
        ensure!(count != 0, "书内没有可读内容");
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !target.exists() {
            fs::rename(path, &target)?;
        } else if sha_file(&target)? != id {
            anyhow::bail!("已有原件损坏，请先备份并修复");
        }
        if tx.execute(
            "INSERT OR IGNORE INTO books(id,title,format,bytes,parts) VALUES(?,?,?,?,?)",
            params![id, title, ext, i64::try_from(bytes)?, count],
        )? > 0
        {
            tx.execute(
                "INSERT INTO sections SELECT ?,n,label,body,entry FROM staging",
                [id],
            )?;
        }
        tx.execute_batch("DROP TABLE staging;")?;
        tx.commit()?;
        self.book(id)
    }
    pub fn contents(&self, id: &str) -> Result<Vec<(u32, String)>> {
        let mut q = self
            .db
            .prepare("SELECT n,label FROM sections WHERE book=? ORDER BY n")?;
        Ok(q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    /// A bounded, read-only window for continuously scrolling text. Prefetching
    /// never updates the visible position or outbox.
    pub fn text_window(&self, id: &str, range: std::ops::Range<u32>) -> Result<Vec<(u32, String)>> {
        ensure!(
            range.start < range.end && range.len() <= 12,
            "无效的预读范围"
        );
        let mut q = self.db.prepare(
            "SELECT n,body FROM sections WHERE book=? AND n>=? AND n<? AND body IS NOT NULL ORDER BY n",
        )?;
        let rows = q
            .query_map(params![id, range.start, range.end], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(rows.len() == range.len(), "找不到正文");
        Ok(rows)
    }

    pub fn save(&self, id: &str, at: Location) -> Result<()> {
        self.validate(id, at)?;
        // One row is the current position and the durable, coalescing outbox.
        self.db.execute("UPDATE books SET part=?2,off=?3,seq=seq+1,dirty=1,touched=unixepoch('subsec') WHERE id=?1 AND (part<>?2 OR off<>?3)",params![id,at.part,at.offset])?;
        Ok(())
    }
    /// Record only displayed pages, never a thumbnail or an off-screen preview.
    /// A resize keeps the original anchor even if it now falls mid-page.
    pub fn displayed(&self, id: &str, at: Location, page: &Page, moved: bool) -> Result<()> {
        self.record_position(id, at, page.fraction, moved)
    }
    /// Commit a visible text anchor and its local progress indicator together.
    pub fn record_position(
        &self,
        id: &str,
        at: Location,
        fraction: f32,
        moved: bool,
    ) -> Result<()> {
        ensure!((0.0..=1.0).contains(&fraction), "无效的阅读进度");
        let tx = self.db.unchecked_transaction()?;
        if moved {
            self.save(id, at)?;
        }
        tx.execute(
            "UPDATE books SET touched=unixepoch('subsec'),
             seq=seq+(revision=0 AND NOT dirty), dirty=dirty OR revision=0
             WHERE id=?1 AND part=?2 AND off=?3 AND remote_part IS NULL",
            params![id, at.part, at.offset],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO views(book,part,off,fraction) VALUES(?,?,?,?)",
            params![id, at.part, at.offset, fraction],
        )?;
        tx.commit()?;
        Ok(())
    }
    fn validate(&self, id: &str, at: Location) -> Result<()> {
        let s: Option<String> = self.db.query_row(
            "SELECT body FROM sections WHERE book=? AND n=?",
            params![id, at.part],
            |r| r.get(0),
        )?;
        if let Some(text) = s {
            ensure!(
                (at.offset as usize) < text.encode_utf16().count(),
                "超出章节范围"
            );
        } else {
            ensure!(at.offset <= 10000, "无效的页内偏移");
        }
        Ok(())
    }
    pub fn resolve(&self, id: &str, use_local: bool) -> Result<()> {
        let b = self.book(id)?;
        let other = b.conflict.context("没有待处理的冲突")?;
        let p = if use_local { b.position } else { other };
        ensure!(self.db.execute("UPDATE books SET part=?,off=?,dirty=?,seq=seq+1,remote_part=NULL,remote_off=NULL WHERE id=? AND revision=? AND remote_part IS NOT NULL",params![p.part,p.offset,use_local,id,b.revision])?==1,"进度有变化，请重新选择");
        Ok(())
    }
    pub fn marks(&self, id: &str) -> Result<Vec<Bookmark>> {
        let mut q = self.db.prepare(
            "SELECT id,part,off,label FROM marks WHERE book=? AND NOT deleted ORDER BY part,off",
        )?;
        Ok(q.query_map([id], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                position: Location {
                    part: r.get(1)?,
                    offset: r.get(2)?,
                },
                label: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
    pub fn toggle_mark(&mut self, id: &str, at: Location, label: &str) -> Result<()> {
        self.validate(id, at)?;
        let tx = self.db.transaction()?;
        if tx.execute(
            "UPDATE marks SET deleted=1, dirty=1 WHERE book=? AND part=? AND off=? AND deleted=0",
            params![id, at.part, at.offset],
        )? == 0
        {
            tx.execute(
                "INSERT INTO marks(id,book,part,off,label) VALUES(?,?,?,?,?)",
                params![
                    Uuid::new_v4().to_string(),
                    id,
                    at.part,
                    at.offset,
                    label.chars().take(120).collect::<String>()
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
pub fn sha_file(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
