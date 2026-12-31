//! Convert the typed rows staged by Reign's offline v2 importer. Never execute
//! SQLite SQL. Only commit once every reference has been checked via FileStore.
use crate::{
    files,
    store::{self, Record, Store},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reign_service::{
    PreviousData,
    sqlx::{self, PgConnection},
};
use rime_protocol::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Blob {
    #[serde(rename = "$bytes")]
    bytes: String,
}
impl Blob {
    fn unpack(&self) -> Result<Vec<u8>> {
        Ok(STANDARD.decode(&self.bytes)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    singleton: i32,
    server: String,
    snapshot: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clock {
    space: String,
    revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    space: String,
    book: String,
    cursor: i64,
    payload: Blob,
    received: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    space: String,
    book: String,
    kind: String,
    id: String,
    deleted: i32,
    payload: Blob,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    space: String,
    book: String,
    device: String,
    seq: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    space: String,
    operation: String,
    fingerprint: String,
    response: Blob,
    expires: i64,
}

impl Entry {
    fn validate<R: Record>(&self, bytes: &[u8], meta: &Meta) -> Result<()> {
        let value: R = serde_json::from_slice(bytes)?;
        ensure!(
            value.id() == self.id
                && Uuid::parse_str(&self.id).is_ok()
                && value.check(meta)
                && i32::from(value.deleted()) == self.deleted,
            "invalid legacy annotation"
        );
        Ok(())
    }
}

fn validate_item(item: &Item, id: &str, cursor: i64, received: i64) -> Result<u64> {
    let n = u64::try_from(received)?;
    ensure!(
        item.meta.valid()
            && item.meta.id == id
            && item.cursor == cursor
            && cursor > 0
            && item.shelf.valid()
            && item.head.revision >= 0
            && item.head.position.part < item.meta.parts
            && item.head.position.offset <= 65536
            && n <= item.meta.bytes
            && item.ready == (n == item.meta.bytes)
            && (item.ready || n.is_multiple_of(BLOCK as u64)),
        "invalid legacy book"
    );
    Ok(n)
}

impl Store {
    pub(super) async fn initialize(&self, previous: Option<PreviousData>) -> Result<()> {
        let mut tx = self.db.begin().await?;
        if let Some(p) = previous
            && p.manifest_version == 2
        {
            self.import(&mut tx, p.schema_version.context("missing SQLite schema")?)
                .await?;
        }
        let (server, snapshot): (String, String) =
            sqlx::query_as("SELECT server,snapshot FROM library WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        Uuid::parse_str(&server)?;
        Uuid::parse_str(&snapshot)?;
        if previous.is_some_and(|p| p.restoring) {
            sqlx::query("UPDATE library SET snapshot=$1 WHERE singleton=1")
                .bind(Uuid::new_v4().to_string())
                .execute(&mut *tx)
                .await?;
        }
        // A missing table on a previously migrated database must fail readiness.
        sqlx::query("SELECT b.received,c.revision,r.deleted,s.seq,t.fingerprint FROM books b,clocks c,records r,sequences s,receipts t LIMIT 0")
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn import(&self, db: &mut PgConnection, version: u32) -> Result<()> {
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM public.reign_legacy_rows")
            .fetch_one(&mut *db)
            .await?;
        let mut handled = 0i64;
        let mut singleton = false;
        // Parent tables first, bounded batches, transactionally consumed last.
        for relation in [
            "library",
            "clocks",
            "books",
            "records",
            "sequences",
            "receipts",
        ] {
            let mut after = 0i64;
            loop {
                let batch: Vec<(i64, String)> = sqlx::query_as(
                    "SELECT ordinal,data::text FROM public.reign_legacy_rows
                     WHERE relation=$1 AND ordinal>$2 ORDER BY ordinal LIMIT 64",
                )
                .bind(relation)
                .bind(after)
                .fetch_all(&mut *db)
                .await?;
                if batch.is_empty() {
                    break;
                }
                for (ordinal, data) in batch {
                    ensure!(ordinal == after + 1, "missing legacy row");
                    match relation {
                        "library" => {
                            let row: Library = serde_json::from_str(&data)?;
                            ensure!(
                                !singleton
                                    && row.singleton == 1
                                    && (version == 1) == row.snapshot.is_none(),
                                "invalid legacy library"
                            );
                            let snapshot =
                                row.snapshot.unwrap_or_else(|| Uuid::new_v4().to_string());
                            Uuid::parse_str(&row.server)?;
                            Uuid::parse_str(&snapshot)?;
                            let updated = sqlx::query(
                                "UPDATE library SET server=$1,snapshot=$2 WHERE singleton=1",
                            )
                            .bind(row.server)
                            .bind(snapshot)
                            .execute(&mut *db)
                            .await?;
                            ensure!(updated.rows_affected() == 1, "missing library");
                            singleton = true;
                        }
                        "clocks" => {
                            let row: Clock = serde_json::from_str(&data)?;
                            ensure!(valid_id(&row.space), "invalid legacy space");
                            sqlx::query("INSERT INTO clocks VALUES ($1,$2)")
                                .bind(row.space)
                                .bind(row.revision)
                                .execute(&mut *db)
                                .await?;
                        }
                        "books" => {
                            let row: Book = serde_json::from_str(&data)?;
                            let payload = row.payload.unpack()?;
                            let item: Item = serde_json::from_slice(&payload)?;
                            let received =
                                validate_item(&item, &row.book, row.cursor, row.received)?;
                            let revision: i64 =
                                sqlx::query_scalar("SELECT revision FROM clocks WHERE space=$1")
                                    .bind(&row.space)
                                    .fetch_one(&mut *db)
                                    .await?;
                            ensure!(item.cursor <= revision, "invalid legacy revision");
                            let mut hash = Sha256::new();
                            for n in 0..received.div_ceil(BLOCK as u64) {
                                let len = item.meta.block_len(n).context("invalid block")?;
                                hash.update(
                                    files::read(&self.files, &row.space, &row.book, n, len).await?,
                                );
                            }
                            ensure!(
                                !item.ready || format!("{:x}", hash.finalize()) == row.book,
                                "legacy original checksum mismatch"
                            );
                            sqlx::query("INSERT INTO books(space,book,cursor,payload,received) VALUES ($1,$2,$3,$4,$5)")
                                .bind(row.space).bind(row.book).bind(row.cursor).bind(payload).bind(row.received)
                                .execute(&mut *db).await?;
                        }
                        "records" => {
                            let row: Entry = serde_json::from_str(&data)?;
                            let item = store::book(db, &row.space, &row.book).await?;
                            let bytes = row.payload.unpack()?;
                            match row.kind.as_str() {
                                Mark::KIND => row.validate::<Mark>(&bytes, &item.meta)?,
                                Annotation::KIND => {
                                    row.validate::<Annotation>(&bytes, &item.meta)?
                                }
                                _ => anyhow::bail!("unsupported annotation type"),
                            }
                            sqlx::query("INSERT INTO records VALUES ($1,$2,$3,$4,$5,$6)")
                                .bind(row.space)
                                .bind(row.book)
                                .bind(row.kind)
                                .bind(row.id)
                                .bind(row.deleted != 0)
                                .bind(bytes)
                                .execute(&mut *db)
                                .await?;
                        }
                        "sequences" => {
                            let row: Device = serde_json::from_str(&data)?;
                            Uuid::parse_str(&row.device)?;
                            sqlx::query("INSERT INTO sequences VALUES ($1,$2,$3,$4)")
                                .bind(row.space)
                                .bind(row.book)
                                .bind(row.device)
                                .bind(row.seq)
                                .execute(&mut *db)
                                .await?;
                        }
                        "receipts" => {
                            let row: Receipt = serde_json::from_str(&data)?;
                            ensure!(
                                version == 2 && valid_id(&row.fingerprint),
                                "invalid legacy receipt"
                            );
                            Uuid::parse_str(&row.operation)?;
                            let bytes = row.response.unpack()?;
                            let reply: Reply = serde_json::from_slice(&bytes)?;
                            ensure!(
                                reply.head.revision >= 0 && reply.head.position.offset <= 65536,
                                "invalid legacy progress"
                            );
                            sqlx::query("INSERT INTO receipts VALUES ($1,$2,$3,$4,$5)")
                                .bind(row.space)
                                .bind(row.operation)
                                .bind(row.fingerprint)
                                .bind(bytes)
                                .bind(row.expires)
                                .execute(&mut *db)
                                .await?;
                        }
                        _ => unreachable!(),
                    }
                    after = ordinal;
                    handled += 1;
                }
            }
        }
        ensure!(
            singleton && handled == rows,
            "unrecognized or missing legacy data"
        );
        let consumed = sqlx::query("DELETE FROM public.reign_legacy_rows")
            .execute(db)
            .await?;
        ensure!(
            consumed.rows_affected() == u64::try_from(rows)?,
            "legacy source changed"
        );
        Ok(())
    }
}
