//! Reign supplies the database and file handles. A namespace is always derived
//! from trusted CallContext values, never from a client-provided identifier.
use anyhow::{Result, ensure};
use reign_service::{
    Bootstrap, FileStore, ServiceDb,
    route::{CancellationToken, Code},
    sqlx::{self, PgConnection},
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

// Serialize mutations only within a personal space. This also orders
// catalog revisions by commit, across async tasks and pooled connections.
pub(super) async fn lock(db: &mut PgConnection, ns: &str) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(ns)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) fn active(cancel: &CancellationToken) -> Result<()> {
    ensure!(!cancel.is_cancelled(), Code::Cancelled);
    Ok(())
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Code::InvalidArgument.into())
}

pub(super) async fn find(
    db: &mut PgConnection,
    space: &str,
    id: &str,
) -> Result<Option<(Item, u64)>> {
    ensure!(valid_id(id), Code::InvalidArgument);
    let row: Option<(Vec<u8>, i64)> =
        sqlx::query_as("SELECT payload,received FROM books WHERE space=$1 AND book=$2")
            .bind(space)
            .bind(id)
            .fetch_optional(db)
            .await?;
    row.map(|(data, n)| Ok((serde_json::from_slice(&data)?, u64::try_from(n)?)))
        .transpose()
}

pub(super) async fn book(db: &mut PgConnection, ns: &str, id: &str) -> Result<Item> {
    find(db, ns, id)
        .await?
        .map(|v| v.0)
        .ok_or_else(|| Code::NotFound.into())
}

pub(super) async fn publish(db: &mut PgConnection, ns: &str, item: &mut Item) -> Result<()> {
    item.cursor = sqlx::query_scalar(
        "INSERT INTO clocks(space,revision) VALUES($1,1)
        ON CONFLICT(space) DO UPDATE SET revision=clocks.revision+1 RETURNING revision",
    )
    .bind(ns)
    .fetch_one(&mut *db)
    .await?;
    sqlx::query(
        "INSERT INTO books(space,book,cursor,payload) VALUES($1,$2,$3,$4)
        ON CONFLICT(space,book) DO UPDATE SET cursor=excluded.cursor,payload=excluded.payload",
    )
    .bind(ns)
    .bind(&item.meta.id)
    .bind(item.cursor)
    .bind(serde_json::to_vec(item)?)
    .execute(db)
    .await?;
    Ok(())
}

async fn catalog(db: &mut PgConnection, ns: &str, after: i64) -> Result<Catalog> {
    ensure!(after >= 0, Code::InvalidArgument);
    let (server, snapshot) =
        sqlx::query_as("SELECT server,snapshot FROM library WHERE singleton=1")
            .fetch_one(&mut *db)
            .await?;
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT payload FROM books WHERE space=$1 AND cursor>$2 ORDER BY cursor LIMIT $3",
    )
    .bind(ns)
    .bind(after)
    .bind(PAGE_SIZE)
    .fetch_all(db)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mut item: Item = serde_json::from_slice(&row)?;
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

async fn progress(db: &mut PgConnection, ns: &str, edit: Change<Progress>) -> Result<Reply> {
    let Change { book: id, value: p } = edit;
    ensure!(
        p.seq > 0
            && p.base >= 0
            && Uuid::parse_str(&p.op).is_ok()
            && Uuid::parse_str(&p.device).is_ok(),
        Code::InvalidArgument
    );
    let mut item = book(db, ns, &id).await?;
    ensure!(
        p.position.part < item.meta.parts && p.position.offset <= 65536,
        Code::InvalidArgument
    );
    sqlx::query("DELETE FROM receipts WHERE space=$1 AND operation IN
        (SELECT operation FROM receipts WHERE space=$1 AND expires<floor(extract(epoch from now()))::bigint
         ORDER BY expires LIMIT 32)").bind(ns).execute(&mut *db).await?;
    let fingerprint = digest(&serde_json::to_vec(&(&id, &p))?);
    let receipt: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT fingerprint,response FROM receipts WHERE space=$1 AND operation=$2")
            .bind(ns)
            .bind(&p.op)
            .fetch_optional(&mut *db)
            .await?;
    if let Some((old, result)) = receipt {
        ensure!(old == fingerprint, Code::Conflict);
        return Ok(serde_json::from_slice(&result)?);
    }
    let fresh = sqlx::query(
        "INSERT INTO sequences VALUES($1,$2,$3,$4) ON CONFLICT(space,book,device)
         DO UPDATE SET seq=excluded.seq WHERE sequences.seq<excluded.seq",
    )
    .bind(ns)
    .bind(&id)
    .bind(&p.device)
    .bind(p.seq)
    .execute(&mut *db)
    .await?
    .rows_affected()
        == 1;
    let changed = p.position != item.head.position;
    let conflict = changed && (!fresh || p.base != item.head.revision);
    if !conflict && (changed || item.head.revision == 0) {
        item.head.revision += 1;
        item.head.position = p.position;
        publish(db, ns, &mut item).await?;
    }
    let result = Reply {
        head: item.head,
        conflict,
    };
    sqlx::query(
        "INSERT INTO receipts VALUES($1,$2,$3,$4,floor(extract(epoch from now()))::bigint+86400)",
    )
    .bind(ns)
    .bind(p.op)
    .bind(fingerprint)
    .bind(serde_json::to_vec(&result)?)
    .execute(db)
    .await?;
    Ok(result)
}

async fn edit(db: &mut PgConnection, ns: &str, edit: Change<ShelfEdit>) -> Result<ShelfReply> {
    ensure!(edit.value.valid(), Code::InvalidArgument);
    let mut item = book(db, ns, &edit.book).await?;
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
        publish(db, ns, &mut item).await?;
    }
    Ok(ShelfReply {
        shelf: item.shelf,
        conflict,
    })
}

async fn records<T: Record>(
    db: &mut PgConnection,
    ns: &str,
    query: Change<String>,
) -> Result<Vec<T>> {
    ensure!(
        query.value.is_empty() || Uuid::parse_str(&query.value).is_ok(),
        Code::InvalidArgument
    );
    book(db, ns, &query.book).await?;
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT payload FROM records WHERE space=$1 AND book=$2 AND kind=$3 AND id>$4 ORDER BY id LIMIT $5",
    ).bind(ns).bind(query.book).bind(T::KIND).bind(query.value).bind(PAGE_SIZE).fetch_all(db).await?;
    rows.into_iter()
        .map(|bytes| Ok(serde_json::from_slice(&bytes)?))
        .collect()
}

async fn save<T: Record>(db: &mut PgConnection, ns: &str, change: Change<Vec<T>>) -> Result<()> {
    ensure!(
        (1..=PAGE_SIZE as usize).contains(&change.value.len()),
        Code::InvalidArgument
    );
    let mut item = book(db, ns, &change.book).await?;
    let mut changed = false;
    for record in change.value {
        ensure!(
            Uuid::parse_str(record.id()).is_ok() && record.check(&item.meta),
            Code::InvalidArgument
        );
        changed |= sqlx::query(
            "INSERT INTO records VALUES($1,$2,$3,$4,$5,$6)
             ON CONFLICT(space,book,kind,id) DO UPDATE SET deleted=true,payload=excluded.payload
             WHERE NOT records.deleted AND excluded.deleted",
        )
        .bind(ns)
        .bind(&change.book)
        .bind(T::KIND)
        .bind(record.id())
        .bind(record.deleted())
        .bind(serde_json::to_vec(&record)?)
        .execute(&mut *db)
        .await?
        .rows_affected()
            > 0;
    }
    if changed {
        publish(db, ns, &mut item).await?;
    }
    Ok(())
}

async fn metadata(db: &mut PgConnection, ns: &str, op: &str, data: &[u8]) -> Result<Vec<u8>> {
    Ok(match op {
        "catalog.list" => serde_json::to_vec(&catalog(db, ns, parse(data)?).await?)?,
        "progress.put" => serde_json::to_vec(&progress(db, ns, parse(data)?).await?)?,
        "shelf.edit" => serde_json::to_vec(&edit(db, ns, parse(data)?).await?)?,
        "marks.list" => serde_json::to_vec(&records::<Mark>(db, ns, parse(data)?).await?)?,
        "notes.list" => serde_json::to_vec(&records::<Annotation>(db, ns, parse(data)?).await?)?,
        "marks.put" => {
            save::<Mark>(db, ns, parse(data)?).await?;
            b"null".to_vec()
        }
        "notes.put" => {
            save::<Annotation>(db, ns, parse(data)?).await?;
            b"null".to_vec()
        }
        _ => return Err(Code::Forbidden.into()),
    })
}

impl Store {
    pub async fn open(b: &Bootstrap) -> Result<Self> {
        let r = b.resources()?;
        ensure!(
            r.data_version == 2
                && r.previous.is_none_or(|p| matches!(
                    (p.manifest_version, p.data_version, p.schema_version),
                    (2, 1, Some(1 | 2)) | (3, 2, Some(1))
                )),
            "Unsupported Rime data format"
        );
        let config: Config = b.config()?;
        ensure!(
            (1..=MAX_BOOK / (1 << 20)).contains(&config.max_book_mib),
            "Invalid book limit"
        );
        let files = b.files()?;
        let db = b
            .database(&[include_str!("../migrations/0001_library.sql")])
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
        let mut tx = self.db.begin().await?;
        if write {
            lock(&mut tx, ns).await?;
        }
        active(cancel)?;
        let value = metadata(&mut tx, ns, op, data).await?;
        active(cancel)?;
        tx.commit().await.map_err(|_| {
            if write {
                Code::OutcomeUnknown
            } else {
                Code::Internal
            }
        })?;
        Ok(value)
    }
}
pub(super) trait Record: Serialize + DeserializeOwned {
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
