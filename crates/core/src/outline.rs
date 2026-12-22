use crate::{Book, Library, Location};
use anyhow::{Result, ensure};

impl Library {
    /// Build navigation without changing the numbered physical sections used for sync.
    pub fn outline(&self, book: &Book) -> Result<Outline> {
        let entries = self.contents(&book.id)?;
        ensure!(!entries.is_empty(), "找不到书籍目录");
        // Match a title page using the original import name even after renaming.
        let mut source = book.clone();
        source.title =
            self.db
                .query_row("SELECT title FROM books WHERE id=?", [&book.id], |r| {
                    r.get(0)
                })?;
        Ok(Outline::new(&source, entries))
    }
}

/// Presentation-only grouping. Stored part numbers and UTF-16 offsets always
/// refer to the original reading order, including the book's own front matter.
pub struct Outline {
    pub items: Vec<(u32, String)>,
    pub front: usize,
}

impl Outline {
    fn new(book: &Book, raw: Vec<(u32, String)>) -> Self {
        let mut items = raw;
        if !book.comic() {
            items.dedup_by(|a, b| a.1 == b.1);
        }
        let mut front = 0;
        if book.format == "epub" {
            // Collapse a leading, recognizable table of contents and its title
            // page. Do not hide a preface, a prologue, or a chapter called 目录.
            for (index, (_, text)) in items.iter().take(5).enumerate() {
                let key = text.split_whitespace().collect::<String>().to_lowercase();
                if matches!(
                    key.as_str(),
                    "目录" | "目錄" | "contents" | "tableofcontents"
                ) {
                    if index + 1 < items.len() {
                        front = index + 1;
                    }
                    break;
                }
                if !matches!(
                    key.as_str(),
                    "扉页"
                        | "封面"
                        | "版权"
                        | "版权页"
                        | "书名页"
                        | "copyright"
                        | "titlepage"
                        | "cover"
                ) && (key.chars().count() < 2 || !book.title.to_lowercase().contains(&key))
                {
                    break;
                }
            }
        }
        Self { items, front }
    }

    /// Only unread files with no previous position start after a leading index.
    /// An explicit jump or synced position, including a front page, takes precedence.
    pub fn open_at(&self, book: &Book, requested: Option<Location>) -> Location {
        requested.unwrap_or_else(|| {
            if !book.dirty && book.revision == 0 && book.position == Location::default() {
                Location {
                    part: self.start(),
                    offset: 0,
                }
            } else {
                book.position
            }
        })
    }

    pub fn index(&self, part: u32) -> usize {
        self.items
            .partition_point(|(n, _)| *n <= part)
            .saturating_sub(1)
    }
    pub fn start(&self) -> u32 {
        self.items[self.front].0
    }
    pub fn label(&self, part: u32) -> &str {
        &self.items[self.index(part)].1
    }
    pub fn caption(&self, part: u32) -> String {
        let index = self.index(part);
        if index < self.front {
            return self.name(index).to_string();
        }
        let text = self.label(part);
        if text.starts_with('第') && text.contains('章') {
            format!(
                "第 {} / {} 章",
                index - self.front + 1,
                self.items.len() - self.front
            )
        } else {
            text.to_owned()
        }
    }
    pub fn name(&self, index: usize) -> &str {
        if index + 1 == self.front {
            "书内目录"
        } else if index == 0
            && self.front > 1
            && !matches!(
                self.items[0].1.as_str(),
                "版权" | "版权页" | "封面" | "扉页"
            )
        {
            "书名页"
        } else {
            &self.items[index].1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Book, Outline};
    use crate::Location;
    fn outline(names: &[&str]) -> Outline {
        let book = Book {
            trashed: false,
            cloud_only: false,
            id: String::new(),
            title: "《春天》".into(),
            format: "epub".into(),
            bytes: 0,
            parts: names.len() as u32,
            position: Location::default(),
            revision: 0,
            dirty: false,
            progress: 0.,
            mark_count: 0,
            section: String::new(),
            conflict: None,
        };
        Outline::new(
            &book,
            names
                .iter()
                .enumerate()
                .map(|(i, s)| (i as u32, s.to_string()))
                .collect(),
        )
    }
    #[test]
    fn maps_continuations_without_renumbering_the_publication() {
        let toc = outline(&["春天", "目 录", "第1章 风", "第1章 风", "第2章 雨"]);
        assert_eq!(toc.start(), 2);
        assert_eq!(toc.front, 2);
        assert_eq!(toc.name(1), "书内目录");
        assert_eq!(toc.index(3), 2);
        assert_eq!(toc.items[3].0, 4);
        assert_eq!(toc.caption(3), "第 1 / 2 章");
        assert_eq!(toc.caption(4), "第 2 / 2 章");
        assert_eq!(outline(&["序", "目录", "正文"]).start(), 0);
        assert_eq!(outline(&["目录"]).start(), 0);
        assert_eq!(outline(&["序章", "第1章"]).start(), 0);
    }
}
