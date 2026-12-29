//! Wire types and the bounded block codec shared by the server and clients.
#[cfg(feature = "online")]
pub mod reign;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;

pub const BLOCK: usize = 1 << 20;
pub const MAX_BOOK: u64 = 16 << 30;
pub const PAGE_SIZE: i64 = 50;
pub const MAX_TITLE_CHARS: usize = 250;
pub fn valid_title(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !name.chars().any(char::is_control)
        && name.chars().count() <= MAX_TITLE_CHARS
}

/// Separate counters prevent a stale title edit from undoing a newer removal,
/// and keep both changes independent from a user's reading position.
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShelfState {
    pub title: Option<String>,
    pub title_version: i64,
    pub trashed: bool,
    pub trash_version: i64,
}
impl ShelfState {
    pub fn valid(&self) -> bool {
        self.title_version >= 0
            && self.trash_version >= 0
            && self.title.as_deref().is_none_or(valid_title)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShelfEdit {
    Rename { base: i64, title: String },
    Trash { base: i64, trashed: bool },
}
impl ShelfEdit {
    pub fn valid(&self) -> bool {
        match self {
            Self::Rename { base, title } => *base >= 0 && valid_title(title),
            Self::Trash { base, .. } => *base >= 0,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub part: u32,
    pub offset: u32,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub id: String,
    pub title: String,
    pub format: String,
    pub bytes: u64,
    pub parts: u32,
}
pub fn valid_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
impl Meta {
    pub fn valid(&self) -> bool {
        valid_id(&self.id)
            && (1..=MAX_BOOK).contains(&self.bytes)
            && (1..=200_000).contains(&self.parts)
            && !self.title.trim().is_empty()
            && !self.title.contains('\0')
            && self.title.len() <= 1024
            && matches!(self.format.as_str(), "txt" | "epub" | "cbz" | "zip")
    }
    pub fn block_len(&self, n: u64) -> Option<usize> {
        let start = n.checked_mul(BLOCK as u64)?;
        if start >= self.bytes {
            return None;
        }
        Some((self.bytes - start).min(BLOCK as u64) as usize)
    }
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub device: String,
    pub seq: i64,
    pub op: String,
    pub base: i64,
    pub position: Location,
}
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Head {
    pub revision: i64,
    pub position: Location,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub head: Head,
    pub conflict: bool,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub id: String,
    pub position: Location,
    pub label: String,
    pub deleted: bool,
}
/// Exclusive end. All offsets count UTF-16 units of the imported text.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TextRange {
    pub start: Location,
    pub end: Location,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Annotation {
    pub id: String,
    pub range: TextRange,
    pub underline: bool,
    pub note: String,
    pub deleted: bool,
}

impl Annotation {
    pub fn valid(&self, parts: u32) -> bool {
        self.range.start < self.range.end
            && self.range.end.part < parts
            && self.range.start.offset <= 65536
            && self.range.end.offset <= 65536
            && self.note.len() <= 4096
            && !self.note.contains('\0')
            && if self.deleted {
                self.note.is_empty() && !self.underline
            } else {
                self.underline || !self.note.trim().is_empty()
            }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Item {
    pub meta: Meta,
    #[serde(default)]
    pub shelf: ShelfState,
    pub head: Head,
    pub ready: bool,
    pub cursor: i64,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Catalog {
    pub server: String,
    /// Stable across upgrades. Rotated when Reign restores a backup.
    pub snapshot: String,
    #[serde(default)]
    pub shelf_edits: bool,
    #[serde(default)]
    pub annotations: bool,
    pub items: Vec<Item>,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Upload {
    pub offset: u64,
    pub ready: bool,
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn encode(raw: &[u8], text: bool) -> Result<(&'static str, Vec<u8>)> {
    ensure!(raw.len() <= BLOCK, "oversized block");
    if text && raw.len() > 8192 {
        let compressed = zstd::bulk::compress(raw, 3)?;
        if compressed.len() * 100 <= raw.len() * 95 {
            return Ok(("zstd", compressed));
        }
    }
    Ok(("identity", raw.to_vec()))
}
pub fn decode(codec: &str, data: &[u8], expected: usize, checksum: &str) -> Result<Vec<u8>> {
    ensure!(
        data.len() <= BLOCK && expected <= BLOCK && expected > 0,
        "bad block length"
    );
    let raw = match codec {
        "identity" => data.to_vec(),
        "zstd" => {
            let mut decoder = zstd::stream::read::Decoder::new(data)?;
            decoder.window_log_max(21)?;
            let mut out = Vec::with_capacity(expected);
            decoder.take(expected as u64 + 1).read_to_end(&mut out)?;
            out
        }
        _ => bail!("unknown codec"),
    };
    ensure!(
        raw.len() == expected && digest(&raw) == checksum,
        "block verification failed"
    );
    Ok(raw)
}

#[test]
fn binary_identity_text_zstd_and_integrity() {
    let sample = "雨停之后，街灯亮了。".repeat(5000).into_bytes();
    for (text, codec) in [(true, "zstd"), (false, "identity")] {
        let (name, encoded) = encode(&sample, text).unwrap();
        assert_eq!(name, codec);
        assert_eq!(
            decode(name, &encoded, sample.len(), &digest(&sample)).unwrap(),
            sample
        );
        assert!(decode(name, &encoded, sample.len() - 1, &digest(&sample)).is_err());
        assert!(decode(name, &encoded, sample.len(), "wrong").is_err());
    }
    assert!(decode("zstd", &[], BLOCK + 1, "").is_err());
}
