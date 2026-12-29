//! One transactional metadata store for the service. Every key is prefixed by a
//! digest of trusted Reign context. Book data lives outside the metadata tree.
use anyhow::{Result, ensure};
use redb::{Database, ReadableDatabase, ReadableTable, Table, TableDefinition};
use reign_service::route::{CancellationToken, Code};
use rime_protocol::{reign::*, *};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    ops::Bound::Excluded,
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

const DATA: TableDefinition<&str, &[u8]> = TableDefinition::new("rime-v1");
type Writer<'a> = Table<'a, &'static str, &'static [u8]>;

pub struct Store {
    db: Database,
    server: String,
    pub(super) root: PathBuf,
    // Unrelated uploads can proceed concurrently without an unbounded lock map.
    pub(super) writers: [Mutex<Option<crate::files::Prefix>>; 64],
}

fn get<T: DeserializeOwned>(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
    key: &str,
) -> Result<Option<T>> {
    Ok(table
        .get(key)?
        .map(|row| serde_json::from_slice(row.value()))
        .transpose()?)
}

fn set(table: &mut Writer<'_>, key: &str, val: &impl Serialize) -> Result<()> {
    table.insert(key, serde_json::to_vec(val)?.as_slice())?;
    Ok(())
}

fn page<T: DeserializeOwned>(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
    prefix: &str,
    after: &str,
) -> Result<Vec<T>> {
    let start = format!("{prefix}{after}");
    let end = format!("{prefix}~");
    let mut page = Vec::new();
    for row in table
        .range((Excluded(start.as_str()), Excluded(end.as_str())))?
        .take(PAGE_SIZE as usize)
    {
        page.push(serde_json::from_slice(row?.1.value())?);
    }
    Ok(page)
}

fn book_key(ns: &str, id: &str) -> String {
    format!("{ns}/book/{id}")
}

fn book(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
    ns: &str,
    id: &str,
) -> Result<Item> {
    ensure!(valid_id(id), Code::InvalidArgument);
    get(table, &book_key(ns, id))?.ok_or_else(|| Code::NotFound.into())
}

fn publish(table: &mut Writer<'_>, ns: &str, item: &mut Item) -> Result<()> {
    let clock = format!("{ns}/clock");
    let next = get::<i64>(table, &clock)?
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(Code::Internal)?;
    set(table, &clock, &next)?;
    if item.cursor > 0 {
        table.remove(format!("{ns}/change/{:019}", item.cursor).as_str())?;
    }
    item.cursor = next;
    set(table, &book_key(ns, &item.meta.id), item)?;
    set(table, &format!("{ns}/change/{next:019}"), &item.meta.id)
}

pub(super) fn active(cancel: &CancellationToken) -> Result<()> {
    ensure!(!cancel.is_cancelled(), Code::Cancelled);
    Ok(())
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Code::InvalidArgument.into())
}

fn reply(value: impl Serialize) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&value)?)
}

// Bound cleanup per write. The sequence fence survives expiry of a replay entry.
fn prune(table: &mut Writer<'_>, ns: &str, now: u64) -> Result<()> {
    let start = format!("{ns}/expire/");
    let end = format!("{start}{now:020}");
    let expired = table
        .range(start.as_str()..end.as_str())?
        .take(32)
        .map(|row| -> Result<_> {
            let (k, v) = row?;
            Ok((
                k.value().to_owned(),
                serde_json::from_slice::<String>(v.value())?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    for (key, id) in expired {
        table.remove(key.as_str())?;
        table.remove(format!("{ns}/request/{id}").as_str())?;
    }
    Ok(())
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("objects"))?;
        let db = Database::builder()
            .set_cache_size(8 << 20)
            .create(root.join("library.redb"))?;
        let tx = db.begin_write()?;
        let server = {
            let mut table = tx.open_table(DATA)?;
            if let Some(server) = get::<String>(&table, "uuid")? {
                Uuid::parse_str(&server)?;
                server
            } else {
                let server = Uuid::new_v4().to_string();
                set(&mut table, "uuid", &server)?;
                server
            }
        };
        tx.commit()?;
        Ok(Self {
            db,
            server,
            root: root.join("objects"),
            writers: std::array::from_fn(|_| Mutex::new(None)),
        })
    }

    fn write<R>(
        &self,
        cancel: &CancellationToken,
        op: impl FnOnce(&mut Writer<'_>) -> Result<R>,
    ) -> Result<R> {
        let tx = self.db.begin_write()?;
        active(cancel)?;
        let value = op(&mut tx.open_table(DATA)?)?;
        active(cancel)?;
        tx.commit()?;
        Ok(value)
    }

    pub(super) fn item(&self, ns: &str, id: &str) -> Result<Item> {
        book(&self.db.begin_read()?.open_table(DATA)?, ns, id)
    }

    pub(super) fn register(
        &self,
        ns: &str,
        meta: Meta,
        ready: bool,
        cancel: &CancellationToken,
    ) -> Result<()> {
        self.write(cancel, |table| {
            let mut item = get::<Item>(table, &book_key(ns, &meta.id))?.unwrap_or_else(|| Item {
                meta: meta.clone(),
                shelf: ShelfState::default(),
                head: Head::default(),
                ready: false,
                cursor: 0,
            });
            ensure!(
                item.meta.bytes == meta.bytes
                    && item.meta.parts == meta.parts
                    && item.meta.format == meta.format,
                Code::Conflict
            );
            if item.cursor == 0 || item.ready != ready {
                item.ready = ready;
                publish(table, ns, &mut item)?;
            }
            Ok(())
        })
    }

    fn catalog(&self, ns: &str, after: i64) -> Result<Catalog> {
        ensure!(after >= 0, Code::InvalidArgument);
        let tx = self.db.begin_read()?;
        let table = tx.open_table(DATA)?;
        let ids: Vec<String> = page(&table, &format!("{ns}/change/"), &format!("{after:019}"))?;
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            let mut item = book(&table, ns, &id)?;
            item.ready &= !item.shelf.trashed;
            items.push(item);
        }
        Ok(Catalog {
            server: self.server.clone(),
            shelf_edits: true,
            annotations: true,
            items,
        })
    }

    fn progress(
        &self,
        ns: &str,
        edit: Change<Progress>,
        cancel: &CancellationToken,
    ) -> Result<Reply> {
        let Change { book: id, value: p } = edit;
        ensure!(
            p.seq > 0
                && p.base >= 0
                && Uuid::parse_str(&p.op).is_ok()
                && Uuid::parse_str(&p.device).is_ok(),
            Code::InvalidArgument
        );
        self.write(cancel, |table| {
            let mut item = book(table, ns, &id)?;
            ensure!(
                p.position.part < item.meta.parts && p.position.offset <= 65536,
                Code::InvalidArgument
            );
            // Route keys are unique across all books in this personal space. Commit the
            // receipt with the progress and keep it for at least 24 hours after a lost reply.
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            prune(table, ns, now)?;
            let request = format!("{ns}/request/{}", p.op);
            let fingerprint = digest(&serde_json::to_vec(&(&id, &p))?);
            if let Some((old, result)) = get::<(String, Reply)>(table, &request)? {
                ensure!(old == fingerprint, Code::Conflict);
                return Ok(result);
            }
            let device = format!("{ns}/seq/{id}/{}", p.device);
            let fresh = get::<i64>(table, &device)?.is_none_or(|seq| seq < p.seq);
            if fresh {
                set(table, &device, &p.seq)?;
            }
            let changed = p.position != item.head.position;
            let conflict = changed && (!fresh || p.base != item.head.revision);
            if !conflict && (changed || item.head.revision == 0) {
                item.head.revision += 1;
                item.head.position = p.position;
                publish(table, ns, &mut item)?;
            }
            let result = Reply {
                head: item.head,
                conflict,
            };
            set(table, &request, &(fingerprint, &result))?;
            set(
                table,
                &format!("{ns}/expire/{:020}/{}", now + 86400, p.op),
                &p.op,
            )?;
            Ok(result)
        })
    }

    fn edit(
        &self,
        ns: &str,
        edit: Change<ShelfEdit>,
        cancel: &CancellationToken,
    ) -> Result<ShelfReply> {
        ensure!(edit.value.valid(), Code::InvalidArgument);
        self.write(cancel, |table| {
            let mut item = book(table, ns, &edit.book)?;
            let shelf = &mut item.shelf;
            let mut conflict = false;
            let before = shelf.clone();
            match edit.value {
                ShelfEdit::Rename { base, title } if shelf.title.as_ref() != Some(&title) => {
                    conflict = base != shelf.title_version;
                    if !conflict {
                        shelf.title = Some(title);
                        shelf.title_version += 1;
                    }
                }
                ShelfEdit::Trash { base, trashed } if shelf.trashed != trashed => {
                    conflict = base != shelf.trash_version;
                    if !conflict {
                        shelf.trashed = trashed;
                        shelf.trash_version += 1;
                    }
                }
                _ => {}
            }
            if *shelf != before {
                publish(table, ns, &mut item)?;
            }
            Ok(ShelfReply {
                shelf: item.shelf,
                conflict,
            })
        })
    }

    fn records<T: Record>(&self, ns: &str, query: Change<String>) -> Result<Vec<T>> {
        ensure!(
            query.value.is_empty() || Uuid::parse_str(&query.value).is_ok(),
            Code::InvalidArgument
        );
        let tx = self.db.begin_read()?;
        let table = tx.open_table(DATA)?;
        book(&table, ns, &query.book)?;
        page(
            &table,
            &format!("{ns}/{}/{}/", T::KIND, query.book),
            &query.value,
        )
    }

    fn save<T: Record>(
        &self,
        ns: &str,
        change: Change<Vec<T>>,
        cancel: &CancellationToken,
    ) -> Result<()> {
        ensure!(
            (1..=PAGE_SIZE as usize).contains(&change.value.len()),
            Code::InvalidArgument
        );
        self.write(cancel, |table| {
            let mut item = book(table, ns, &change.book)?;
            let mut changed = false;
            for record in change.value {
                ensure!(
                    Uuid::parse_str(record.id()).is_ok() && record.check(&item.meta),
                    Code::InvalidArgument
                );
                let key = format!("{ns}/{}/{}/{}", T::KIND, change.book, record.id());
                if get::<T>(table, &key)?.is_none_or(|old| !old.deleted() && record.deleted()) {
                    set(table, &key, &record)?;
                    changed = true;
                }
            }
            if changed {
                publish(table, ns, &mut item)?;
            }
            Ok(())
        })
    }

    pub fn handle(
        &self,
        ns: &str,
        op: &str,
        data: &[u8],
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>> {
        active(cancel)?;
        ensure!(valid_id(ns), Code::Forbidden);
        match op {
            "catalog.list" => reply(self.catalog(ns, parse(data)?)?),
            "book.begin" => reply(self.begin(ns, parse(data)?, cancel)?),
            "block.get" => self.download(ns, parse(data)?),
            "block.put" => reply(self.upload(ns, data, cancel)?),
            "progress.put" => reply(self.progress(ns, parse(data)?, cancel)?),
            "shelf.edit" => reply(self.edit(ns, parse(data)?, cancel)?),
            "marks.list" => reply(self.records::<Mark>(ns, parse(data)?)?),
            "notes.list" => reply(self.records::<Annotation>(ns, parse(data)?)?),
            "marks.put" => {
                self.save::<Mark>(ns, parse(data)?, cancel)?;
                reply(())
            }
            "notes.put" => {
                self.save::<Annotation>(ns, parse(data)?, cancel)?;
                reply(())
            }
            _ => Err(Code::Forbidden.into()),
        }
    }
}

trait Record: Serialize + DeserializeOwned {
    const KIND: &'static str;
    fn id(&self) -> &str;
    fn deleted(&self) -> bool;
    fn check(&self, meta: &Meta) -> bool;
}
impl Record for Mark {
    const KIND: &'static str = "marks";
    fn id(&self) -> &str {
        &self.id
    }
    fn deleted(&self) -> bool {
        self.deleted
    }
    fn check(&self, m: &Meta) -> bool {
        self.position.part < m.parts
            && self.position.offset <= 65536
            && self.label.len() <= 512
            && !self.label.contains('\0')
    }
}
impl Record for Annotation {
    const KIND: &'static str = "notes";
    fn id(&self) -> &str {
        &self.id
    }
    fn deleted(&self) -> bool {
        self.deleted
    }
    fn check(&self, m: &Meta) -> bool {
        !matches!(m.format.as_str(), "zip" | "cbz") && self.valid(m.parts)
    }
}
