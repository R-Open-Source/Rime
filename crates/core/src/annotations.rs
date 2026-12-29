//! Text lookup and personal annotations. Coordinates are stable across font,
// column and page changes. Only the local database contains preview excerpts.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug)]
pub struct Passage {
    pub range: TextRange,
    pub excerpt: String,
}

#[derive(Default)]
pub struct SearchPage {
    pub hits: Vec<Passage>,
    pub more: bool,
}

#[derive(Clone, Debug)]
pub struct SavedAnnotation {
    pub entry: Annotation,
    pub excerpt: String,
}

/// Return only valid grapheme boundaries, also accepting the exclusive end.
fn byte_at(text: &str, offset: u32) -> Result<usize> {
    let mut n = 0;
    for (i, g) in text.grapheme_indices(true) {
        if n == offset {
            return Ok(i);
        }
        n += g.encode_utf16().count() as u32;
        if n > offset {
            break;
        }
    }
    ensure!(n == offset, "文字位置无效");
    Ok(text.len())
}

fn clip(text: &str, max: usize) -> String {
    let mut chars = text.graphemes(true);
    let mut s = chars
        .by_ref()
        .take(max)
        .collect::<String>()
        .replace(['\n', '\r'], " ");
    if chars.next().is_some() {
        s.push('…');
    }
    s
}

impl Library {
    /// Search a part at a time. Carry enough tail to find a phrase split by
    /// the storage limit, without creating another copy of a whole book.
    pub fn search_text(&self, id: &str, query: &str) -> Result<SearchPage> {
        const LIMIT: usize = 200;
        let needle = query.trim().to_ascii_lowercase();
        ensure!(
            !needle.is_empty() && needle.len() <= 1024,
            "搜索词需在 1 至 1024 字节之间"
        );
        let mut q = self.db.prepare(
            "SELECT n,body,label FROM sections WHERE book=? AND body IS NOT NULL ORDER BY n",
        )?;
        let mut rows = q.query([id])?;
        let mut page = SearchPage::default();
        let mut tail = String::new();
        let mut prior = String::new();
        let mut base = 0;
        while let Some(row) = rows.next()? {
            let part: u32 = row.get(0)?;
            let body: String = row.get(1)?;
            let title: String = row.get(2)?;
            if prior != title {
                tail.clear();
            }
            prior = title;
            let split = tail.len();
            tail.push_str(&body);
            let lower = tail.to_ascii_lowercase();
            let mut last = 0;
            let mut units = 0u32;
            for (i, _) in lower.match_indices(&needle) {
                let end = i + needle.len();
                if end <= split {
                    continue;
                }
                // Skip partial combining sequences instead of splitting them.
                let before = tail.floor_char_boundary(i.saturating_sub(112));
                let after = tail.ceil_char_boundary((end + 160).min(tail.len()));
                let context = &tail[before..after];
                let at_boundary = |j: usize| {
                    j == after || context.grapheme_indices(true).any(|(p, _)| before + p == j)
                };
                if !at_boundary(i) || !at_boundary(end) {
                    continue;
                }
                if page.hits.len() == LIMIT {
                    page.more = true;
                    return Ok(page);
                }
                units += tail[last..i].encode_utf16().count() as u32;
                last = i;
                let start = if i < split {
                    Location {
                        part: part - 1,
                        offset: base + units,
                    }
                } else {
                    Location {
                        part,
                        offset: units - tail[..split].encode_utf16().count() as u32,
                    }
                };
                let finish = Location {
                    part,
                    offset: if i >= split {
                        start.offset + needle.encode_utf16().count() as u32
                    } else {
                        tail[split..end].encode_utf16().count() as u32
                    },
                };
                let left = tail[before..i]
                    .grapheme_indices(true)
                    .rev()
                    .nth(9)
                    .map_or(before, |(n, _)| before + n);
                let excerpt = format!(
                    "{}{}",
                    if left > 0 { "…" } else { "" },
                    clip(&tail[left..after], 52)
                );
                page.hits.push(Passage {
                    range: TextRange { start, end: finish },
                    excerpt,
                });
            }
            let from = body.ceil_char_boundary(body.len().saturating_sub(needle.len() - 1));
            base = body[..from].encode_utf16().count() as u32;
            tail.clear();
            tail.push_str(&body[from..]);
        }
        Ok(page)
    }

    pub fn annotations(&self, id: &str) -> Result<Vec<SavedAnnotation>> {
        let mut q = self
            .db
            .prepare("SELECT payload,excerpt FROM annotations WHERE book=? AND NOT deleted")?;
        let mut list = Vec::new();
        let mut rows = q.query([id])?;
        while let Some(row) = rows.next()? {
            list.push(SavedAnnotation {
                entry: serde_json::from_str(&row.get::<_, String>(0)?)?,
                excerpt: row.get(1)?,
            });
        }
        list.sort_by_key(|a| (a.entry.range.start, a.entry.range.end));
        Ok(list)
    }

    fn excerpt(&self, id: &str, a: &Annotation) -> Result<String> {
        let from = a.range.start;
        let to = a.range.end;
        let first = self.text_window(id, from.part..from.part + 1)?.remove(0).1;
        let begin = byte_at(&first, from.offset)?;
        if from.part == to.part {
            return Ok(clip(&first[begin..byte_at(&first, to.offset)?], 72));
        }
        let last = self.text_window(id, to.part..to.part + 1)?.remove(0).1;
        let end = byte_at(&last, to.offset)?;
        let mut preview = first[begin..].to_owned();
        let mut next = from.part + 1;
        while next <= to.part && preview.graphemes(true).take(73).count() <= 72 {
            if next == to.part {
                preview.push_str(&last[..end]);
            } else {
                preview.push_str(&self.text_window(id, next..next + 1)?[0].1);
            }
            next += 1;
        }
        Ok(clip(&preview, 72))
    }

    /// Replacing an entry instead of mutating its ID keeps both authors'
    /// versions if two devices edit the same note while offline.
    pub fn save_annotation(
        &mut self,
        id: &str,
        previous: Option<&str>,
        mut range: TextRange,
        underline: bool,
        note: &str,
    ) -> Result<()> {
        let book = self.book(id)?;
        ensure!(!book.comic() && !book.trashed, "无法标记此书");
        if range.end.offset == u32::MAX {
            let p = range.end.part;
            ensure!(p < book.parts, "无效的标记范围");
            range.end.offset = self.text_window(id, p..p + 1)?[0].1.encode_utf16().count() as u32;
        }
        let next = if underline || !note.trim().is_empty() {
            let a = Annotation {
                id: Uuid::new_v4().to_string(),
                range,
                underline,
                note: note.trim().to_owned(),
                deleted: false,
            };
            ensure!(a.valid(book.parts), "范围无效或批注超过 4096 字节");
            let quote = self.excerpt(id, &a)?;
            Some((a, quote))
        } else {
            None
        };
        let tx = self.db.transaction()?;
        if let Some(old) = previous {
            let payload: String = tx
                .query_row(
                    "SELECT payload FROM annotations WHERE book=? AND id=? AND NOT deleted",
                    params![id, old],
                    |r| r.get(0),
                )
                .context("这条批注已更新，请重新打开")?;
            let mut prior: Annotation = serde_json::from_str(&payload)?;
            ensure!(prior.range == range, "标记位置不一致");
            if next
                .as_ref()
                .is_some_and(|(a, _)| a.underline == prior.underline && a.note == prior.note)
            {
                return Ok(());
            }
            prior.deleted = true;
            prior.underline = false;
            prior.note.clear();
            tx.execute("UPDATE annotations SET deleted=1,dirty=1,payload=?,excerpt='' WHERE book=? AND id=?",params![serde_json::to_string(&prior)?,id,old])?;
        }
        if let Some((a, quote)) = next {
            tx.execute(
                "INSERT INTO annotations(book,id,payload,excerpt) VALUES(?,?,?,?)",
                params![id, a.id, serde_json::to_string(&a)?, quote],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    #[cfg(any(feature = "online", test))]
    pub(super) fn merge_annotations(
        &mut self,
        id: &str,
        parts: u32,
        incoming: Vec<Annotation>,
    ) -> Result<()> {
        let mut data = Vec::new();
        for a in incoming {
            ensure!(
                Uuid::parse_str(&a.id).is_ok() && a.valid(parts),
                "无效的远程批注"
            );
            if !a.deleted
                && self
                    .db
                    .prepare("SELECT 1 FROM annotations WHERE book=? AND id=?")?
                    .exists(params![id, a.id])?
            {
                continue;
            }
            let quote = if a.deleted {
                String::new()
            } else {
                self.excerpt(id, &a)?
            };
            data.push((a, quote));
        }
        if data.is_empty() {
            return Ok(());
        }
        let tx = self.db.transaction()?;
        for (a, quote) in data {
            tx.execute("INSERT INTO annotations(book,id,payload,excerpt,deleted,dirty) VALUES(?,?,?,?,?,0)
                ON CONFLICT(book,id) DO UPDATE SET payload=excluded.payload,deleted=1,dirty=0,excerpt='' WHERE excluded.deleted",
                params![id,a.id,serde_json::to_string(&a)?,quote,a.deleted])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_annotate_across_a_storage_split() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("sample.txt");
        let mut lib = Library::open(dir.path().join("library"))?;
        let prefix = "a".repeat(24 * 1024 - 4);
        std::fs::write(&file, format!("{prefix}🕰️蓝桥 Rime\n第二章 归来\n晨光\n"))?;
        let book = lib.import(file)?;
        // A variation selector is part of the preceding grapheme.
        assert!(lib.search_text(&book.id, "🕰")?.hits.is_empty());
        let matches = lib.search_text(&book.id, "🕰️蓝桥 rIMe")?;
        assert_eq!(matches.hits.len(), 1);
        let span = matches.hits[0].range;
        assert_eq!(
            span.start,
            Location {
                part: 0,
                offset: prefix.len() as u32
            }
        );
        assert_eq!(span.end, Location { part: 1, offset: 7 });
        assert!(lib.search_text(&book.id, "Rime\n第二章")?.hits.is_empty());
        let common = lib.search_text(&book.id, "a")?;
        assert!(common.more);
        assert_eq!(common.hits.len(), 200);
        assert!(lib.search_text(&book.id, "   ").is_err());
        assert!(lib.search_text(&book.id, &"a".repeat(1025)).is_err());
        lib.save_annotation(&book.id, None, span, true, "  跨段\n批注  ")?;
        let saved = lib.annotations(&book.id)?.remove(0);
        assert_eq!(saved.excerpt, "🕰️蓝桥 Rime");
        assert_eq!(saved.entry.note, "跨段\n批注");
        let old = Some(saved.entry.id.as_str());
        assert!(
            lib.save_annotation(&book.id, old, span, false, &"b".repeat(4097))
                .is_err()
        );
        let mut invalid = span;
        invalid.start.offset += 1;
        assert!(
            lib.save_annotation(&book.id, None, invalid, true, "")
                .is_err()
        );
        assert_eq!(lib.annotations(&book.id)?.len(), 1);
        lib.save_annotation(&book.id, old, span, false, "")?;
        lib.merge_annotations(&book.id, book.parts, vec![saved.entry])?;
        assert!(
            lib.annotations(&book.id)?.is_empty(),
            "late replay resurrected a deletion"
        );
        Ok(())
    }
}
