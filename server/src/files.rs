//! Immutable book blocks are scoped to the authenticated personal space.
//! Keys are unchanged from Reign v2, including for interrupted uploads.
use crate::store::{self, Store, active};
use anyhow::{Result, ensure};
use reign_service::{
    FileStore,
    route::{CancellationToken, Code},
    sqlx,
};
use rime_protocol::{reign::*, *};
use sha2::{Digest, Sha256};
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

pub(super) async fn read(
    files: &FileStore,
    ns: &str,
    id: &str,
    number: u64,
    len: usize,
) -> Result<Vec<u8>> {
    // A fixed-size slice also bounds memory for malformed legacy objects.
    let mut raw = vec![0; len];
    let mut sink = std::io::Cursor::new(&mut raw[..]);
    let info = files
        .get(ns, &key(id, number), &mut sink)
        .await?
        .ok_or(Code::NotFound)?;
    ensure!(
        sink.position() == len as u64 && info.size == len as u64 && info.sha256 == digest(&raw),
        Code::Internal
    );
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
        let mut tx = self.db.begin().await?;
        store::lock(&mut tx, ns).await?;
        active(cancel)?;
        let upload = if let Some((item, offset)) = store::find(&mut tx, ns, &meta.id).await? {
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
            Upload {
                ready: item.ready,
                offset,
            }
        } else {
            ensure!(
                meta.bytes <= (self.config.max_book_mib << 20),
                Code::TooLarge
            );
            let mut item = Item {
                meta,
                head: Head::default(),
                shelf: ShelfState::default(),
                ready: false,
                cursor: 0,
            };
            store::publish(&mut tx, ns, &mut item).await?;
            Upload {
                ready: false,
                offset: 0,
            }
        };
        active(cancel)?;
        tx.commit().await.map_err(|_| Code::OutcomeUnknown)?;
        Ok(upload)
    }

    async fn lookup(&self, space: &str, id: &str) -> Result<(Item, u64)> {
        let mut db = self.db.acquire().await?;
        store::find(&mut db, space, id)
            .await?
            .ok_or_else(|| Code::NotFound.into())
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
        let wire = wire.to_owned();
        let raw = spawn_blocking(move || decode(&header.codec, &wire, len, &header.sha256))
            .await?
            .map_err(|_| Code::InvalidArgument)?;
        let mut state = if let Some(previous) = slot.take()
            && previous.ns == ns
            && previous.book == id
            && previous.bytes == start
        {
            previous.state
        } else {
            // A restart evicts the hash, never the committed prefix.
            let mut state = Sha256::new();
            for n in 0..number {
                active(cancel)?;
                state.update(read(&self.files, ns, &id, n, BLOCK).await?);
            }
            state
        };
        state.update(&raw);
        active(cancel)?;
        let valid = !ready || format!("{:x}", state.clone().finalize()) == id;
        if valid {
            let info = self.files.put(ns, &key(&id, number), &raw[..]).await?;
            ensure!(
                info.size == len as u64 && info.sha256 == digest(&raw),
                Code::Internal
            );
        }
        // No SQL connection is held during S3 I/O. The next begin returns
        // the last committed offset, so a retry reuses the unreferenced slot.
        let mut tx = self.db.begin().await?;
        store::lock(&mut tx, ns).await?;
        active(cancel)?;
        let committed = if valid { offset } else { 0 };
        let changed =
            sqlx::query("UPDATE books SET received=$1 WHERE space=$2 AND book=$3 AND received=$4")
                .bind(i64::try_from(committed)?)
                .bind(ns)
                .bind(&id)
                .bind(i64::try_from(start)?)
                .execute(&mut *tx)
                .await?
                .rows_affected();
        ensure!(changed == 1, Code::Conflict);
        if valid && ready {
            let mut item = store::book(&mut tx, ns, &id).await?;
            item.ready = true;
            store::publish(&mut tx, ns, &mut item).await?;
        }
        active(cancel)?;
        tx.commit().await.map_err(|_| Code::OutcomeUnknown)?;
        if !valid {
            for n in 0..=number {
                self.files.remove(ns, &key(&id, n)).await?;
            }
            return Err(Code::InvalidArgument.into());
        }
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
        active(cancel)?;
        let raw = read(&self.files, ns, &block.book, block.number, len).await?;
        let token = cancel.clone();
        spawn_blocking(move || {
            active(&token)?;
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
