//! Reign supplies the database and file handles. A namespace is always derived
//! from trusted CallContext values, never from a client-provided identifier.
use anyhow::{Result, ensure};
use reign_service::{
    Bootstrap, FileStore, ServiceDb,
    route::{CancellationToken, Code},
    rusqlite::{Connection, OptionalExtension, Transaction, params},
};
use rime_protocol::{reign::*, *};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub read_only: bool,
    pub max_book_mib: u64,
}

pub struct Store {
    pub(super) db: ServiceDb,
    pub(super) files: FileStore,
    pub(super) config: Config,
    pub(super) writers: [Mutex<Option<crate::files::Prefix>>; 64],
}

pub(super) fn library(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(include_str!("../migrations/0001_library.sql"))?;
    tx.execute(
        "INSERT INTO library VALUES(1,?)",
        [Uuid::new_v4().to_string()],
    )?;
    Ok(())
}

fn receipts(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(include_str!("../migrations/0002_receipts.sql"))?;
    tx.execute(
        "UPDATE library SET snapshot=? WHERE singleton=1",
        [Uuid::new_v4().to_string()],
    )?;
    Ok(())
}

pub(super) fn active(cancel: &CancellationToken) -> Result<()> {
    ensure!(!cancel.is_cancelled(), Code::Cancelled);
    Ok(())
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Code::InvalidArgument.into())
}

pub(super) fn find(db: &Connection, space: &str, id: &str) -> Result<Option<(Item, u64)>> {
    ensure!(valid_id(id), Code::InvalidArgument);
    let row: Option<(Vec<u8>, i64)> = db
        .query_row(
            "SELECT payload,received FROM books WHERE space=? AND book=?",
            params![space, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(data, n)| Ok((serde_json::from_slice(&data)?, u64::try_from(n)?)))
        .transpose()
}

pub(super) fn book(db: &Connection, ns: &str, id: &str) -> Result<Item> {
    find(db, ns, id)?
        .map(|v| v.0)
        .ok_or_else(|| Code::NotFound.into())
}

pub(super) fn publish(db: &Connection, ns: &str, item: &mut Item) -> Result<()> {
    item.cursor = db.query_row(
        "INSERT INTO clocks(space,revision) VALUES(?,1)
        ON CONFLICT(space) DO UPDATE SET revision=revision+1 RETURNING revision",
        [ns],
        |row| row.get(0),
    )?;
    db.execute(
        "INSERT INTO books(space,book,cursor,payload) VALUES(?,?,?,?)
        ON CONFLICT(space,book) DO UPDATE SET cursor=excluded.cursor,payload=excluded.payload",
        params![ns, item.meta.id, item.cursor, serde_json::to_vec(item)?],
    )?;
    Ok(())
}

fn catalog(db: &Connection, ns: &str, after: i64) -> Result<Catalog> {
    ensure!(after >= 0, Code::InvalidArgument);
    let (server, snapshot) = db.query_row(
        "SELECT server,snapshot FROM library WHERE singleton=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut q = db.prepare_cached(
        "SELECT payload FROM books WHERE space=? AND cursor>? ORDER BY cursor LIMIT ?",
    )?;
    let mut rows = q.query(params![ns, after, PAGE_SIZE])?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        let mut item: Item = serde_json::from_slice(row.get_ref(0)?.as_blob()?)?;
        item.ready &= !item.shelf.trashed;
        items.push(item);
    }
    Ok(Catalog {
        server,
        snapshot,
        shelf_edits: true,
        annotations: true,
        items,
    })
}

fn progress(db: &Connection, ns: &str, edit: Change<Progress>) -> Result<Reply> {
    let Change { book: id, value: p } = edit;
    ensure!(
        p.seq > 0
            && p.base >= 0
            && Uuid::parse_str(&p.op).is_ok()
            && Uuid::parse_str(&p.device).is_ok(),
        Code::InvalidArgument
    );
    let mut item = book(db, ns, &id)?;
    ensure!(
        p.position.part < item.meta.parts && p.position.offset <= 65536,
        Code::InvalidArgument
    );
    db.execute("DELETE FROM receipts WHERE space=?1 AND operation IN
        (SELECT operation FROM receipts WHERE space=?1 AND expires<unixepoch() ORDER BY expires LIMIT 32)",[ns])?;
    let fingerprint = digest(&serde_json::to_vec(&(&id, &p))?);
    let receipt: Option<(String, Vec<u8>)> = db
        .query_row(
            "SELECT fingerprint,response FROM receipts WHERE space=? AND operation=?",
            params![ns, p.op],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((old, result)) = receipt {
        ensure!(old == fingerprint, Code::Conflict);
        return Ok(serde_json::from_slice(&result)?);
    }
    let fresh = db.execute(
        "INSERT INTO sequences VALUES(?,?,?,?) ON CONFLICT(space,book,device)
        DO UPDATE SET seq=excluded.seq WHERE sequences.seq<excluded.seq",
        params![ns, id, p.device, p.seq],
    )? == 1;
    let changed = p.position != item.head.position;
    let conflict = changed && (!fresh || p.base != item.head.revision);
    if !conflict && (changed || item.head.revision == 0) {
        item.head.revision += 1;
        item.head.position = p.position;
        publish(db, ns, &mut item)?;
    }
    let result = Reply {
        head: item.head,
        conflict,
    };
    db.execute(
        "INSERT INTO receipts VALUES(?,?,?,?,unixepoch()+86400)",
        params![ns, p.op, fingerprint, serde_json::to_vec(&result)?],
    )?;
    Ok(result)
}

fn edit(db: &Connection, ns: &str, edit: Change<ShelfEdit>) -> Result<ShelfReply> {
    ensure!(edit.value.valid(), Code::InvalidArgument);
    let mut item = book(db, ns, &edit.book)?;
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
        publish(db, ns, &mut item)?;
    }
    Ok(ShelfReply {
        shelf: item.shelf,
        conflict,
    })
}

fn records<T: Record>(db: &Connection, ns: &str, query: Change<String>) -> Result<Vec<T>> {
    ensure!(
        query.value.is_empty() || Uuid::parse_str(&query.value).is_ok(),
        Code::InvalidArgument
    );
    book(db, ns, &query.book)?;
    let mut q=db.prepare_cached("SELECT payload FROM records WHERE space=? AND book=? AND kind=? AND id>? ORDER BY id LIMIT ?")?;
    let mut rows = q.query(params![ns, query.book, T::KIND, query.value, PAGE_SIZE])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        result.push(serde_json::from_slice(row.get_ref(0)?.as_blob()?)?);
    }
    Ok(result)
}

fn save<T: Record>(db: &Connection, ns: &str, change: Change<Vec<T>>) -> Result<()> {
    ensure!(
        (1..=PAGE_SIZE as usize).contains(&change.value.len()),
        Code::InvalidArgument
    );
    let mut item = book(db, ns, &change.book)?;
    let mut changed = false;
    let mut write = db.prepare_cached(
        "INSERT INTO records VALUES(?,?,?,?,?,?)
        ON CONFLICT(space,book,kind,id) DO UPDATE SET deleted=1,payload=excluded.payload
        WHERE records.deleted=0 AND excluded.deleted=1",
    )?;
    for record in change.value {
        ensure!(
            Uuid::parse_str(record.id()).is_ok() && record.check(&item.meta),
            Code::InvalidArgument
        );
        changed |= write.execute(params![
            ns,
            change.book,
            T::KIND,
            record.id(),
            record.deleted(),
            serde_json::to_vec(&record)?
        ])? > 0;
    }
    if changed {
        publish(db, ns, &mut item)?;
    }
    Ok(())
}

fn metadata(db: &Connection, ns: &str, op: &str, data: &[u8]) -> Result<Vec<u8>> {
    Ok(match op {
        "catalog.list" => serde_json::to_vec(&catalog(db, ns, parse(data)?)?)?,
        "progress.put" => serde_json::to_vec(&progress(db, ns, parse(data)?)?)?,
        "shelf.edit" => serde_json::to_vec(&edit(db, ns, parse(data)?)?)?,
        "marks.list" => serde_json::to_vec(&records::<Mark>(db, ns, parse(data)?)?)?,
        "notes.list" => serde_json::to_vec(&records::<Annotation>(db, ns, parse(data)?)?)?,
        "marks.put" => {
            save::<Mark>(db, ns, parse(data)?)?;
            b"null".to_vec()
        }
        "notes.put" => {
            save::<Annotation>(db, ns, parse(data)?)?;
            b"null".to_vec()
        }
        _ => return Err(Code::Forbidden.into()),
    })
}

impl Store {
    pub async fn open(b: &Bootstrap) -> Result<Self> {
        let r = b.resources()?;
        ensure!(
            r.data_version == 1
                && r.previous
                    .is_none_or(|p| p.manifest_version == 2 && p.data_version == 1),
            "Unsupported Rime data format"
        );
        let config: Config = b.config()?;
        ensure!(
            (1..=MAX_BOOK / (1 << 20)).contains(&config.max_book_mib),
            "Invalid book limit"
        );
        let files = b.files()?;
        let restoring = r.previous.is_some_and(|p| p.restoring);
        let db = b.database(&[library, receipts]).await?;
        db.transaction(move |conn| {
            let (id, snapshot): (String, String) = conn.query_row(
                "SELECT server,snapshot FROM library WHERE singleton=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Uuid::parse_str(&id)?;
            Uuid::parse_str(&snapshot)?;
            if restoring {
                conn.execute(
                    "UPDATE library SET snapshot=? WHERE singleton=1",
                    [Uuid::new_v4().to_string()],
                )?;
            }
            conn.prepare("SELECT book,received FROM books LIMIT 0")?;
            conn.prepare("SELECT fingerprint FROM receipts LIMIT 0")?;
            Ok(())
        })
        .await?;
        Ok(Self {
            db,
            files,
            config,
            writers: std::array::from_fn(|_| Mutex::new(None)),
        })
    }

    pub async fn handle(
        &self,
        ns: &str,
        op: &str,
        data: &[u8],
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>> {
        active(cancel)?;
        ensure!(valid_id(ns), Code::Forbidden);
        let write = scope(op).ok_or(Code::Forbidden)? == "rime:write";
        ensure!(!write || !self.config.read_only, Code::Forbidden);
        match op {
            "book.begin" => {
                return Ok(serde_json::to_vec(
                    &self.begin(ns, parse(data)?, cancel).await?,
                )?);
            }
            "block.get" => return self.download(ns, parse(data)?, cancel).await,
            "block.put" => return Ok(serde_json::to_vec(&self.upload(ns, data, cancel).await?)?),
            _ => {}
        }
        let (ns, op, data, cancel) = (ns.to_owned(), op.to_owned(), data.to_vec(), cancel.clone());
        let execute = move |db: &Connection| {
            active(&cancel)?;
            let value = metadata(db, &ns, &op, &data)?;
            active(&cancel)?;
            Ok(value)
        };
        if write {
            self.db.transaction(move |tx| execute(tx)).await
        } else {
            self.db.run(move |conn| execute(conn)).await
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
