//! Stored blocks are immutable objects. Reign can reuse them across upgrades.
//! No host path, archive member or book title appears in a storage key.
use crate::store::{self, Store, active};
use anyhow::{Result, ensure};
use reign_service::{
    FileStore,
    route::{CancellationToken, Code},
    rusqlite::params,
};
use rime_protocol::{reign::*, *};
use sha2::{Digest, Sha256};
use std::io::Read;
use tokio::task::spawn_blocking;

pub(super) struct Prefix {
    book: String,
    ns: String,
    bytes: u64,
    state: Sha256,
}

fn key(id: &str, n: u64) -> String {
    format!("{id}-{n:05}")
}

fn read(files: &FileStore, ns: &str, id: &str, number: u64, len: usize) -> Result<Vec<u8>> {
    let file = files.open(ns, &key(id, number))?.ok_or(Code::NotFound)?;
    let mut raw = Vec::with_capacity(len);
    file.take(len as u64 + 1).read_to_end(&mut raw)?;
    ensure!(raw.len() == len, Code::Internal);
    Ok(raw)
}

impl Store {
    fn slot(&self, ns: &str, id: &str) -> usize {
        let hash = Sha256::digest([ns.as_bytes(), id.as_bytes()].concat());
        hash[0] as usize % self.writers.len()
    }

    pub(super) async fn begin(
        &self,
        ns: &str,
        meta: Meta,
        cancel: &CancellationToken,
    ) -> Result<Upload> {
        ensure!(meta.valid(), Code::InvalidArgument);
        let _slot = self.writers[self.slot(ns, &meta.id)].lock().await;
        let (space, cancel, limit) = (
            ns.to_owned(),
            cancel.clone(),
            self.config.max_book_mib << 20,
        );
        self.db
            .transaction(move |db| {
                active(&cancel)?;
                if let Some((item, offset)) = store::find(db, &space, &meta.id)? {
                    ensure!(
                        item.meta.bytes == meta.bytes
                            && item.meta.parts == meta.parts
                            && item.meta.format == meta.format,
                        Code::Conflict
                    );
                    ensure!(
                        offset <= meta.bytes && item.ready == (offset == meta.bytes),
                        Code::Internal
                    );
                    return Ok(Upload {
                        ready: item.ready,
                        offset,
                    });
                }
                ensure!(meta.bytes <= limit, Code::TooLarge);
                let mut item = Item {
                    meta,
                    head: Head::default(),
                    shelf: ShelfState::default(),
                    ready: false,
                    cursor: 0,
                };
                store::publish(db, &space, &mut item)?;
                active(&cancel)?;
                Ok(Upload {
                    ready: false,
                    offset: 0,
                })
            })
            .await
    }

    async fn lookup(&self, space: &str, id: &str) -> Result<(Item, u64)> {
        let (space, id) = (space.to_owned(), id.to_owned());
        self.db
            .run(move |db| store::find(db, &space, &id)?.ok_or_else(|| Code::NotFound.into()))
            .await
    }

    pub(super) async fn upload(
        &self,
        ns: &str,
        packet: &[u8],
        cancel: &CancellationToken,
    ) -> Result<Upload> {
        let (header, wire) = unpack(packet).map_err(|_| Code::InvalidArgument)?;
        let Block { book: id, number } = header.block;
        ensure!(valid_id(&id), Code::InvalidArgument);
        let mut slot = self.writers[self.slot(ns, &id)].lock().await;
        let (item, start) = self.lookup(ns, &id).await?;
        let size = item.meta.bytes;
        let len = item.meta.block_len(number).ok_or(Code::InvalidArgument)?;
        if item.ready {
            return Ok(Upload {
                ready: true,
                offset: size,
            });
        }
        ensure!(start == number * BLOCK as u64, Code::Conflict);
        active(cancel)?;
        let offset = start + len as u64;
        let ready = offset == size;
        let previous = slot.take();
        let wire = wire.to_owned();
        let files = self.files.clone();
        let name = id.clone();
        let space = ns.to_owned();
        let token = cancel.clone();
        let hash = spawn_blocking(move || -> Result<Option<Sha256>> {
            let raw = decode(&header.codec, &wire, len, &header.sha256)
                .map_err(|_| Code::InvalidArgument)?;
            let mut hash = if let Some(prefix) = previous
                && prefix.ns == space
                && prefix.book == name
                && prefix.bytes == start
            {
                prefix.state
            } else {
                // Rebuild only the confirmed prefix after a restart or cache eviction.
                let mut state = Sha256::new();
                for n in 0..number {
                    active(&token)?;
                    state.update(read(&files, &space, &name, n, BLOCK)?);
                }
                state
            };
            hash.update(&raw);
            if ready && format!("{:x}", hash.clone().finalize()) != name {
                return Ok(None);
            }
            active(&token)?;
            ensure!(
                files.put(&space, &key(&name, number), raw.as_slice())? == len as u64,
                Code::Internal
            );
            Ok(Some(hash))
        })
        .await??;
        let valid = hash.is_some();
        let committed = if valid { offset } else { 0 };
        let space = ns.to_owned();
        let book = id.clone();
        let token = cancel.clone();
        // File publication is atomic. If the service stops before this commit,
        // the next request overwrites the same unreferenced slot at the old offset.
        self.db
            .transaction(move |db| {
                active(&token)?;
                let changed = db.execute(
                    "UPDATE books SET received=? WHERE space=? AND book=? AND received=?",
                    params![
                        i64::try_from(committed)?,
                        space,
                        book,
                        i64::try_from(start)?
                    ],
                )?;
                ensure!(changed == 1, Code::Conflict);
                if valid && ready {
                    let mut item = store::book(db, &space, &book)?;
                    item.ready = true;
                    store::publish(db, &space, &mut item)?;
                }
                active(&token)
            })
            .await?;
        let Some(state) = hash else {
            let files = self.files.clone();
            let space = ns.to_owned();
            spawn_blocking(move || -> Result<()> {
                for n in 0..=number {
                    files.remove(&space, &key(&id, n))?;
                }
                Ok(())
            })
            .await??;
            return Err(Code::InvalidArgument.into());
        };
        if !ready {
            *slot = Some(Prefix {
                ns: ns.to_owned(),
                book: id,
                bytes: offset,
                state,
            });
        }
        Ok(Upload { offset, ready })
    }

    pub(super) async fn download(
        &self,
        ns: &str,
        block: Block,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>> {
        let (item, _) = self.lookup(ns, &block.book).await?;
        ensure!(item.ready && !item.shelf.trashed, Code::NotFound);
        let len = item
            .meta
            .block_len(block.number)
            .ok_or(Code::InvalidArgument)?;
        let (files, ns, token) = (self.files.clone(), ns.to_owned(), cancel.clone());
        spawn_blocking(move || {
            active(&token)?;
            let raw = read(&files, &ns, &block.book, block.number, len)?;
            let (codec, data) = encode(&raw, item.meta.format == "txt")?;
            active(&token)?;
            pack(
                &Header {
                    block,
                    codec: codec.to_owned(),
                    sha256: digest(&raw),
                },
                &data,
            )
        })
        .await?
    }
}
