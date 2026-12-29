//! Display names and recoverable shelf membership are independent of the
//! immutable file, its imported name, its reading position, and its bookmarks.
use super::*;
use rime_protocol::valid_title;
#[cfg(feature = "online")]
use rime_protocol::{Meta, ShelfEdit, ShelfState};

#[cfg(feature = "online")]
fn field(edit: &ShelfEdit) -> &'static str {
    match edit {
        ShelfEdit::Rename { .. } => "title",
        ShelfEdit::Trash { .. } => "trash",
    }
}

impl Library {
    /// Active books plus the recycle bin, including metadata-only entries.
    /// Normal clients that request books() never see removed books.
    pub fn inventory(&self) -> Result<Vec<Book>> {
        let mut q = self.db.prepare(&format!(
            "SELECT {FIELDS},s.changed AS removed_at FROM books
             LEFT JOIN (SELECT book,changed FROM shelf WHERE trashed) s ON s.book=books.id
             ORDER BY books.touched DESC,books.rowid DESC"
        ))?;
        let mut books = Vec::new();
        let mut removed = Vec::<(f64, Book)>::new();
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let book = read_book(row)?;
            if book.trashed {
                removed.push((row.get("removed_at")?, book));
            } else {
                books.push(book);
            }
        }
        // A shared data folder can contain cloud-only trash after switching
        // editions. Offline cannot fetch it. Keep it intact for Online.
        #[cfg(feature = "online")]
        {
            let mut q = self.db.prepare(
                "SELECT remote_meta,title,changed FROM shelf WHERE remote_meta IS NOT NULL
             AND NOT EXISTS(SELECT 1 FROM books WHERE id=shelf.book) ORDER BY changed DESC",
            )?;
            let mut rows = q.query([])?;
            while let Some(row) = rows.next()? {
                let meta: Meta = serde_json::from_str(&row.get::<_, String>(0)?)?;
                removed.push((
                    row.get(2)?,
                    Book {
                        id: meta.id,
                        title: row.get::<_, Option<String>>(1)?.unwrap_or(meta.title),
                        format: meta.format,
                        parts: meta.parts,
                        bytes: meta.bytes,
                        trashed: true,
                        cloud_only: true,
                        position: Location::default(),
                        progress: 0.,
                        section: String::new(),
                        revision: 0,
                        dirty: false,
                        mark_count: 0,
                        conflict: None,
                    },
                ));
            }
        }
        removed.sort_by(|a, b| b.0.total_cmp(&a.0));
        books.extend(removed.into_iter().map(|(_, book)| book));
        Ok(books)
    }

    pub fn rename_book(&self, id: &str, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(
            valid_title(title),
            "书名需为 1 至 250 个字符，不能包含换行或控制字符"
        );
        let b = self.book(id)?;
        ensure!(!b.trashed, "请先恢复书籍");
        if title == b.title {
            return Ok(());
        }
        let count = self.db.execute(
            "INSERT INTO shelf(book,title,title_dirty) VALUES(?1,?2,1)
             ON CONFLICT(book) DO UPDATE SET title=?2,title_dirty=1 WHERE NOT trashed",
            params![id, title],
        )?;
        ensure!(count == 1, "请先恢复书籍");
        Ok(())
    }

    pub fn set_trashed(&self, id: &str, trashed: bool) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        let available: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM books WHERE id=?1)
             OR (?2 AND EXISTS(SELECT 1 FROM shelf WHERE book=?1 AND remote_meta IS NOT NULL))",
            params![id, cfg!(feature = "online")],
            |r| r.get(0),
        )?;
        ensure!(available, "未找到书籍");
        tx.execute(
            "INSERT INTO shelf(book,trashed,trash_dirty) VALUES(?1,?2,1)
             ON CONFLICT(book) DO UPDATE SET trashed=?2,trash_dirty=1,
             changed=unixepoch('subsec') WHERE trashed<>?2",
            params![id, trashed],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Select modifications for the next sync. A book discarded before its
    /// first upload never leaves this device solely to announce its deletion.
    #[cfg(feature = "online")]
    pub(crate) fn pending_shelf(&self) -> Result<Vec<(String, ShelfEdit)>> {
        let mut q = self.db.prepare(
            "SELECT book,title,title_version,title_dirty,trashed,trash_version,trash_dirty
             FROM shelf WHERE (title_dirty OR trash_dirty) AND
             (NOT trashed OR remote_meta IS NOT NULL OR book IN (SELECT book FROM uploaded))",
        )?;
        let mut rows = q.query([])?;
        let mut changes = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if row.get::<_, bool>(3)? {
                changes.push((
                    id.clone(),
                    ShelfEdit::Rename {
                        title: row.get(1)?,
                        base: row.get(2)?,
                    },
                ));
            }
            if row.get::<_, bool>(6)? {
                changes.push((
                    id,
                    ShelfEdit::Trash {
                        trashed: row.get(4)?,
                        base: row.get(5)?,
                    },
                ));
            }
        }
        Ok(changes)
    }

    /// Only the holder of sync.lock accesses this outbox. A lost response
    /// must be reconciled before submitting a later change to the same field.
    #[cfg(feature = "online")]
    pub(crate) fn freeze_shelf(&self, id: &str, desired: &ShelfEdit) -> Result<ShelfEdit> {
        let key = field(desired);
        self.db.execute(
            "INSERT OR IGNORE INTO shelf_outbox(book,field,payload) VALUES(?,?,?)",
            params![id, key, serde_json::to_string(desired)?],
        )?;
        let payload: String = self.db.query_row(
            "SELECT payload FROM shelf_outbox WHERE book=? AND field=?",
            params![id, key],
            |row| row.get(0),
        )?;
        Ok(serde_json::from_str(&payload)?)
    }

    /// A newer local edit may arrive during a Route request. Acknowledge only
    /// the exact value sent and keep any newer intent queued on its new base.
    #[cfg(feature = "online")]
    pub(crate) fn merge_shelf(
        &self,
        id: &str,
        remote: &ShelfState,
        meta: Option<&Meta>,
        sent: Option<&ShelfEdit>,
    ) -> Result<()> {
        ensure!(remote.valid(), "服务器返回的书架信息无效");
        if remote == &ShelfState::default() && sent.is_none() {
            return Ok(());
        }
        let tx = self.db.unchecked_transaction()?;
        tx.execute("INSERT OR IGNORE INTO shelf(book) VALUES(?)", [id])?;
        let name = if let Some(ShelfEdit::Rename { title, .. }) = sent {
            Some(title)
        } else {
            None
        };
        let trash = if let Some(ShelfEdit::Trash { trashed, .. }) = sent {
            Some(*trashed)
        } else {
            None
        };
        tx.execute(
            "UPDATE shelf SET
                title=CASE WHEN NOT title_dirty OR title=?2 THEN ?3 ELSE title END,
                title_dirty=CASE WHEN title=?2 THEN 0 ELSE title_dirty END,title_version=?4
              WHERE book=?1 AND title_version<=?4 AND (NOT title_dirty OR ?2 IS NOT NULL)",
            params![id, name, remote.title, remote.title_version],
        )?;
        tx.execute(
            "UPDATE shelf SET
                trashed=CASE WHEN NOT trash_dirty OR trashed=?2 THEN ?3 ELSE trashed END,
                trash_dirty=CASE WHEN trashed=?2 THEN 0 ELSE trash_dirty END,
                changed=CASE WHEN trashed<>?3 THEN unixepoch('subsec') ELSE changed END,
                trash_version=?4
              WHERE book=?1 AND trash_version<=?4 AND (NOT trash_dirty OR ?2 IS NOT NULL)",
            params![id, trash, remote.trashed, remote.trash_version],
        )?;
        if let Some(edit) = sent {
            tx.execute(
                "DELETE FROM shelf_outbox WHERE book=? AND field=?",
                params![id, field(edit)],
            )?;
        }
        if let Some(meta) = meta {
            let json = if remote.trashed {
                Some(serde_json::to_string(meta)?)
            } else {
                None
            };
            tx.execute(
                "UPDATE shelf SET remote_meta=? WHERE book=?",
                params![json, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_editions_retains_remote_trash_without_offering_offline_downloads() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let lib = Library::open(temp.path())?;
        let id = rime_protocol::digest(b"local test");
        let remote =
            serde_json::json!({"id":id,"format":"txt","title":"test","bytes":10,"parts":1});
        lib.db.execute(
            "INSERT INTO shelf(book,trashed,remote_meta) VALUES(?,1,?)",
            params![id, serde_json::to_string(&remote)?],
        )?;
        let entries = lib.inventory()?;
        if cfg!(feature = "online") {
            assert_eq!(entries.len(), 1);
            assert!(entries[0].cloud_only && entries[0].trashed);
        } else {
            assert!(entries.is_empty());
            assert!(lib.set_trashed(&id, false).is_err());
        }
        assert_eq!(
            lib.db.query_row(
                "SELECT count(*) FROM shelf WHERE book=? AND trashed AND remote_meta IS NOT NULL",
                [id],
                |r| r.get::<_, u32>(0)
            )?,
            1
        );
        Ok(())
    }
}
