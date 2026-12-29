//! Immutable originals and resumable 1 MiB transfers. No caller chooses a path.
use crate::store::{Store, active};
use anyhow::{Result, ensure};
use reign_service::route::{CancellationToken, Code};
use rime_protocol::{reign::*, *};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::MutexGuard,
    time::SystemTime,
};

/// A bounded, disposable cache avoids rereading a whole comic on the final
/// request. Recompute from disk after restart, eviction, or a changed partial.
pub(super) struct Prefix {
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
    state: Sha256,
}

fn resume(
    slot: Option<Prefix>,
    path: &Path,
    meta: &fs::Metadata,
    cancel: &CancellationToken,
) -> Result<Sha256> {
    if let Some(prefix) = slot
        && prefix.path == path
        && prefix.bytes == meta.len()
        && prefix.modified == meta.modified()?
    {
        return Ok(prefix.state);
    }
    let mut hash = Sha256::new();
    if meta.len() != 0 {
        let mut file = File::open(path)?;
        let mut buf = vec![0; BLOCK];
        loop {
            active(cancel)?;
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
    }
    Ok(hash)
}

impl Store {
    fn slot(&self, ns: &str, id: &str) -> Result<MutexGuard<'_, Option<Prefix>>> {
        ensure!(valid_id(id), Code::InvalidArgument);
        let key = Sha256::digest([ns.as_bytes(), id.as_bytes()].concat());
        self.writers[key[0] as usize % self.writers.len()]
            .lock()
            .map_err(|_| Code::Internal.into())
    }

    pub(super) fn begin(&self, ns: &str, meta: Meta, cancel: &CancellationToken) -> Result<Upload> {
        ensure!(meta.valid(), Code::InvalidArgument);
        let id = &meta.id;
        let _writer = self.slot(ns, id)?;
        let dir = self.root.join(ns);
        fs::create_dir_all(&dir)?;
        let ready = dir.join(id).try_exists()?;
        let mut offset = 0;
        let partial = dir.join(format!("{id}.part"));
        if ready {
            offset = fs::metadata(dir.join(id))?.len();
            ensure!(offset == meta.bytes, Code::Conflict);
        } else if partial.try_exists()? {
            let size = partial.metadata()?.len();
            // A crash may leave the last block incomplete or not yet verified.
            offset = (size.min(meta.bytes - 1) / BLOCK as u64) * BLOCK as u64;
            if size != offset {
                let existing = self.item(ns, id)?;
                ensure!(existing.meta.bytes == meta.bytes, Code::Conflict);
                active(cancel)?;
                OpenOptions::new()
                    .write(true)
                    .open(&partial)?
                    .set_len(offset)?;
            }
        }
        self.register(ns, meta, ready, cancel)?;
        Ok(Upload { ready, offset })
    }

    pub(super) fn upload(
        &self,
        ns: &str,
        packet: &[u8],
        cancel: &CancellationToken,
    ) -> Result<Upload> {
        let (header, wire) = unpack(packet).map_err(|_| Code::InvalidArgument)?;
        let Block { book: id, number } = header.block;
        let mut writer = self.slot(ns, &id)?;
        let item = self.item(ns, &id)?;
        let len = item.meta.block_len(number).ok_or(Code::InvalidArgument)?;
        let dir = self.root.join(ns);
        if item.ready && dir.join(&id).is_file() {
            return Ok(Upload {
                ready: true,
                offset: item.meta.bytes,
            });
        }
        let raw =
            decode(&header.codec, wire, len, &header.sha256).map_err(|_| Code::InvalidArgument)?;
        let path = dir.join(format!("{id}.part"));
        active(cancel)?;
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        let meta = file.metadata()?;
        let start = meta.len();
        ensure!(start == number * BLOCK as u64, Code::Conflict);
        let mut hasher = resume(writer.take(), &path, &meta, cancel)?;
        hasher.update(&raw);
        active(cancel)?;
        file.write_all(&raw)?;
        file.sync_data()?;
        let meta = file.metadata()?;
        drop(file);
        let offset = start + len as u64;
        let ready = offset == item.meta.bytes;
        ensure!(meta.len() == offset, Code::Internal);
        if !ready {
            *writer = Some(Prefix {
                path,
                bytes: offset,
                modified: meta.modified()?,
                state: hasher,
            });
        } else {
            if format!("{:x}", hasher.finalize()) != id {
                fs::remove_file(path)?;
                return Err(Code::InvalidArgument.into());
            }
            active(cancel)?;
            fs::rename(path, dir.join(&id))?;
            let mut permissions = meta.permissions();
            permissions.set_readonly(true);
            fs::set_permissions(dir.join(&id), permissions)?;
            #[cfg(unix)]
            File::open(&dir)?.sync_all()?;
            // A crash between rename and commit is healed by the next book.begin.
            self.register(ns, item.meta, true, cancel)?;
        }
        Ok(Upload { offset, ready })
    }

    pub(super) fn download(&self, ns: &str, block: Block) -> Result<Vec<u8>> {
        let item = self.item(ns, &block.book)?;
        ensure!(item.ready && !item.shelf.trashed, Code::NotFound);
        let len = item
            .meta
            .block_len(block.number)
            .ok_or(Code::InvalidArgument)?;
        let mut file = File::open(self.root.join(ns).join(&block.book))?;
        file.seek(SeekFrom::Start(block.number * BLOCK as u64))?;
        let mut raw = vec![0; len];
        file.read_exact(&mut raw)?;
        let (codec, data) = encode(&raw, item.meta.format == "txt")?;
        pack(
            &Header {
                block,
                codec: codec.into(),
                sha256: digest(&raw),
            },
            &data,
        )
    }
}
