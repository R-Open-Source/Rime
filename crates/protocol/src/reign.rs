//! Rime / 1 operations. The gateway supplies the authenticated personal space.
//! Requests have no client-supplied account or destination field.
use crate::{BLOCK, ShelfState, digest};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const SERVICE: &str = "rime";
pub const API: u16 = 1;
pub const CLIENTS: [&str; 4] = ["rime-desktop", "rime-android", "rime-ios", "rime-pico"];
pub const SCOPES: [&str; 4] = ["profile", "offline_access", "rime:read", "rime:write"];
pub const OPERATIONS: [&str; 10] = [
    "catalog.list",
    "book.begin",
    "block.get",
    "block.put",
    "shelf.edit",
    "progress.put",
    "marks.list",
    "marks.put",
    "notes.list",
    "notes.put",
];

pub fn scope(name: &str) -> Option<&'static str> {
    match name {
        "catalog.list" | "block.get" | "marks.list" | "notes.list" => Some("rime:read"),
        "book.begin" | "block.put" | "shelf.edit" | "progress.put" | "marks.put" | "notes.put" => {
            Some("rime:write")
        }
        _ => None,
    }
}

pub fn binary(name: &str) -> bool {
    matches!(name, "block.get" | "block.put")
}

/// An unambiguous, path-safe identity. Display names and device IDs are mutable.
pub fn partition(issuer: &str, sub: &str, space: &str) -> String {
    digest(&serde_json::to_vec(&(issuer, sub, space)).expect("string tuple"))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change<T> {
    pub book: String,
    pub value: T,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShelfReply {
    pub shelf: ShelfState,
    pub conflict: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub book: String,
    pub number: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub block: Block,
    pub codec: String,
    pub sha256: String,
}

// A single bounded JSON line followed by the exact bytes, no Base64 expansion.
pub fn pack(header: &Header, data: &[u8]) -> Result<Vec<u8>> {
    let mut output = serde_json::to_vec(header)?;
    ensure!(output.len() < 4096 && data.len() <= BLOCK, "分块超出限制");
    output.push(b'\n');
    output.extend_from_slice(data);
    Ok(output)
}

pub fn unpack(input: &[u8]) -> Result<(Header, &[u8])> {
    let end = input
        .iter()
        .take(4096)
        .position(|&b| b == b'\n')
        .ok_or_else(|| anyhow::anyhow!("缺少分块信息"))?;
    let bytes = &input[end + 1..];
    ensure!(!bytes.is_empty() && bytes.len() <= BLOCK, "无效的分块大小");
    Ok((serde_json::from_slice(&input[..end])?, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_and_unambiguous_partition() {
        assert!(OPERATIONS.iter().all(|name| scope(name).is_some()));
        assert!(scope("books.purge").is_none());
        assert_ne!(partition("x", "a/b", "c"), partition("x", "a", "b/c"));
        assert_ne!(partition("x", "a", "c"), partition("y", "a", "c"));
        assert_ne!(partition("x", "a", "c"), partition("x", "b", "c"));
        assert_ne!(partition("x", "a", "c"), partition("x", "a", "d"));
    }

    #[test]
    fn binary_block_does_not_expand_with_json() -> Result<()> {
        let bytes = vec![b'\n'; BLOCK];
        let header = Header {
            block: Block {
                book: digest(&bytes),
                number: 1,
            },
            codec: "identity".into(),
            sha256: digest(&bytes),
        };
        let packet = pack(&header, &bytes)?;
        assert!(packet.len() < BLOCK + 256);
        let (output, data) = unpack(&packet)?;
        assert_eq!(output.block, header.block);
        assert_eq!(data, bytes);
        assert!(unpack(&bytes).is_err());
        assert!(unpack(&vec![b' '; 5000]).is_err());
        assert!(unpack(&[packet, vec![1]].concat()).is_err());
        Ok(())
    }
}
