use crate::{Library, Location, formats::MAX_IMAGE};
use anyhow::{Result, ensure};
use rusqlite::params;
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::PathBuf,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub columns: usize,
    pub rows: usize,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            columns: 64,
            rows: 18,
        }
    }
}

#[derive(Clone, Serialize, Debug)]
pub struct Page {
    pub label: String,
    pub position: Location,
    pub prev: Option<Location>,
    pub next: Option<Location>,
    pub fraction: f32,
    pub text: String,
    pub image: Option<PathBuf>,
}

// Page boundaries are measured in UTF-16 units, never in rendered page numbers.
fn breaks(text: &str, layout: Layout) -> Vec<(usize, u32)> {
    let mut starts = vec![(0, 0)];
    let (mut width, mut line, mut offset) = (0, 0, 0);
    for (at, g) in text.grapheme_indices(true) {
        let w = g.width();
        if width != 0 && width + w > layout.columns.max(2) && g != "\n" {
            line += 1;
            width = 0;
        }
        if line >= layout.rows.max(1) {
            starts.push((at, offset));
            line = 0;
        }
        if g == "\n" {
            line += 1;
            width = 0;
        } else {
            width += w;
        }
        offset += g.encode_utf16().count() as u32;
    }
    starts
}
impl Library {
    pub fn page(&self, id: &str, at: Location, layout: Layout) -> Result<Page> {
        let book = self.book(id)?;
        let n = at.part;
        let (label, body, entry): (String, Option<String>, Option<u32>) = self.db.query_row(
            "SELECT label,body,entry FROM sections WHERE book=? AND n=?",
            params![id, n],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut prev = n.checked_sub(1).map(|part| Location { part, offset: 0 });
        let mut next = (n + 1 < book.parts).then_some(Location {
            part: n + 1,
            offset: 0,
        });
        if let Some(index) = entry {
            return Ok(Page {
                position: at,
                prev,
                next,
                label,
                text: String::new(),
                image: Some(self.image_file(id, index)?),
                fraction: (n + 1) as f32 / book.parts as f32,
            });
        }
        let body = body.unwrap_or_default();
        let starts = breaks(&body, layout);
        let index = starts.partition_point(|(_, offset)| *offset <= at.offset) - 1;
        if index > 0 {
            prev = Some(Location {
                part: n,
                offset: starts[index - 1].1,
            })
        } else if let Some(ref mut p) = prev {
            let previous: String = self.db.query_row(
                "SELECT body FROM sections WHERE book=? AND n=?",
                params![id, p.part],
                |r| r.get(0),
            )?;
            p.offset = breaks(&previous, layout).last().unwrap().1;
        }
        let end = if let Some(&(end, offset)) = starts.get(index + 1) {
            next = Some(Location { part: n, offset });
            end
        } else {
            body.len()
        };
        let fraction = (n as f32 + (index + 1) as f32 / starts.len() as f32) / book.parts as f32;
        Ok(Page {
            label,
            position: Location {
                part: n,
                offset: starts[index].1,
            },
            prev,
            next,
            text: body[starts[index].0..end].trim_end().into(),
            image: None,
            fraction,
        })
    }

    fn image_file(&self, id: &str, index: u32) -> Result<PathBuf> {
        let cache = self.root.join("cache");
        let mut zip = zip::ZipArchive::new(File::open(self.original(id)?)?)?;
        let mut entry = zip.by_index(index as usize)?;
        let name = entry.name()?;
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        ensure!(
            matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"),
            "不支持的图片格式"
        );
        let out = cache.join(format!("{id}-{index}.{ext}"));
        if out.is_file() {
            File::open(&out)?
                .set_modified(std::time::SystemTime::now())
                .ok();
            return Ok(out);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&cache)?;
        let read = io::copy(&mut (&mut entry).take(MAX_IMAGE + 1), &mut tmp)?;
        ensure!(
            read > 0 && read == entry.size() && read <= MAX_IMAGE,
            "漫画图片长度不符"
        );
        tmp.persist(&out)?;
        let mut entries: Vec<_> = fs::read_dir(cache)?
            .flatten()
            .filter_map(|item| {
                let meta = item.metadata().ok()?;
                if !meta.is_file() || item.file_name().to_string_lossy().starts_with('.') {
                    return None;
                }
                Some((meta.modified().ok()?, meta.len(), item.path()))
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.0));
        let mut used = 0;
        for (_, size, path) in entries {
            used += size;
            if used > 128 << 20 && path != out {
                let _ = fs::remove_file(path);
            }
        }
        Ok(out)
    }
}
