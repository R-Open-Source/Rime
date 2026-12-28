//! Self-hosted Rime server. A deployment is a single private library.
mod files;
use anyhow::{Context, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use rime_protocol::*;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx_core::{
    migrate::{Migration, MigrationType, Migrator},
    query::query,
    query_scalar::query_scalar,
    row::Row,
};
use sqlx_postgres::{PgConnection, PgPool, PgPoolOptions, PgRow};
use std::{env, path::PathBuf, sync::Arc};
use subtle::ConstantTimeEq;
use uuid::Uuid;

struct App {
    pool: PgPool,
    dir: PathBuf,
    key: [u8; 32],
    server: String,
    writer: tokio::sync::Mutex<()>,
}
type Shared = Arc<App>;
type Api<T> = Result<T, Error>;
struct Error(StatusCode, &'static str);
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}
const BAD: Error = Error(StatusCode::BAD_REQUEST, "invalid request");
const MISSING: Error = Error(StatusCode::NOT_FOUND, "unknown book");
const CONFLICT: Error = Error(StatusCode::CONFLICT, "version conflict");
impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(e: E) -> Self {
        eprintln!("Rime: {:#}", e.into());
        Self(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
    }
}
async fn authorize(State(s): State<Shared>, req: Request, next: Next) -> Response {
    let token = req
        .headers()
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("");
    if !bool::from(s.key.ct_eq(Sha256::digest(token.as_bytes()).as_slice())) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(req).await
}
#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: i64,
}
fn item(row: &PgRow) -> Api<Item> {
    Ok(Item {
        meta: serde_json::from_value(row.try_get("meta")?)?,
        shelf: serde_json::from_value(row.try_get("shelf")?)?,
        ready: row.try_get("ready")?,
        cursor: row.try_get("cursor_id")?,
        head: Head {
            position: serde_json::from_value(row.try_get("location")?)?,
            revision: row.try_get("revision")?,
        },
    })
}
async fn catalog(State(s): State<Shared>, Query(q): Query<After>) -> Api<Json<Catalog>> {
    let rows = query("SELECT * FROM books WHERE cursor_id>$1 ORDER BY cursor_id LIMIT $2")
        .bind(q.after)
        .bind(PAGE_SIZE)
        .fetch_all(&s.pool)
        .await?;
    Ok(Json(Catalog {
        server: s.server.clone(),
        shelf_edits: true,
        annotations: true,
        items: rows
            .iter()
            .map(|row| {
                let mut entry = item(row)?;
                // Older clients must not download new files from the trash.
                if entry.shelf.trashed {
                    entry.ready = false;
                }
                Ok(entry)
            })
            .collect::<Api<_>>()?,
    }))
}
async fn book(s: &App, id: &str) -> Api<Item> {
    let row = query("SELECT * FROM books WHERE id=$1")
        .bind(id)
        .fetch_optional(&s.pool)
        .await?
        .ok_or(MISSING)?;
    item(&row)
}
async fn lock(db: &mut PgConnection) -> Api<()> {
    query("SELECT clock FROM library WHERE singleton FOR UPDATE")
        .fetch_one(db)
        .await?;
    Ok(())
}
async fn publish(db: &mut PgConnection, id: &str) -> Api<()> {
    query(
        "WITH c AS (UPDATE library SET clock=clock+1 WHERE singleton RETURNING clock)
        UPDATE books SET cursor_id=c.clock FROM c WHERE books.id=$1",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

fn valid_pos(meta: &Meta, p: Location) -> bool {
    p.part < meta.parts && p.offset <= 65536
}

async fn advance(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Json(p): Json<Progress>,
) -> Api<(StatusCode, Json<Reply>)> {
    if p.seq <= 0
        || p.base < 0
        || Uuid::parse_str(&p.op).is_err()
        || Uuid::parse_str(&p.device).is_err()
    {
        return Err(BAD);
    }
    let mut tx = s.pool.begin().await?;
    lock(&mut tx).await?;
    let db = &mut *tx;
    let req = serde_json::to_value(&p)?;
    let reply: Reply = if let Some(row) =
        query("SELECT book,request,response FROM receipts WHERE operation=$1")
            .bind(&p.op)
            .fetch_optional(&mut *db)
            .await?
    {
        if row.get::<String, _>("book") != id || row.get::<Value, _>("request") != req {
            return Err(CONFLICT);
        }
        serde_json::from_value(row.get("response"))?
    } else {
        let row = query("SELECT * FROM books WHERE id=$1")
            .bind(&id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(MISSING)?;
        let mut b = item(&row)?;
        if !valid_pos(&b.meta, p.position) {
            return Err(BAD);
        }
        let pos = serde_json::to_value(p.position)?;
        let new = query(
            "INSERT INTO devices(book,device,seq,location) VALUES($1,$2,$3,$4)
            ON CONFLICT(book,device) DO UPDATE SET seq=excluded.seq,location=excluded.location
            WHERE devices.seq<excluded.seq",
        )
        .bind(&id)
        .bind(&p.device)
        .bind(p.seq)
        .bind(&pos)
        .execute(&mut *db)
        .await?
        .rows_affected()
            == 1;
        let conflict = p.position != b.head.position && (!new || p.base != b.head.revision);
        // Opening a one-page book is meaningful even when its first anchor is (0, 0).
        if !conflict && (p.position != b.head.position || b.head.revision == 0) {
            b.head.revision += 1;
            b.head.position = p.position;
            query("UPDATE books SET location=$1,revision=$2 WHERE id=$3")
                .bind(pos)
                .bind(b.head.revision)
                .bind(&id)
                .execute(&mut *db)
                .await?;
            publish(db, &id).await?;
        }
        let r = Reply {
            head: b.head,
            conflict,
        };
        query("INSERT INTO receipts(operation,book,request,response) VALUES($1,$2,$3,$4)")
            .bind(&p.op)
            .bind(&id)
            .bind(req)
            .bind(serde_json::to_value(&r)?)
            .execute(db)
            .await?;
        r
    };
    tx.commit().await?;
    Ok((
        if reply.conflict {
            StatusCode::CONFLICT
        } else {
            StatusCode::OK
        },
        Json(reply),
    ))
}
async fn edit_shelf(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Json(edit): Json<ShelfEdit>,
) -> Api<(StatusCode, Json<ShelfState>)> {
    if !valid_id(&id) || !edit.valid() {
        return Err(BAD);
    }
    let mut tx = s.pool.begin().await?;
    lock(&mut tx).await?;
    let row = query("SELECT * FROM books WHERE id=$1")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(MISSING)?;
    let mut shelf = item(&row)?.shelf;
    let before = shelf.clone();
    // A retry of the same value is a no-op even if the first response was lost.
    let conflict = match edit {
        ShelfEdit::Rename { base, title } if shelf.title.as_ref() != Some(&title) => {
            if base != shelf.title_version {
                true
            } else {
                shelf.title = Some(title);
                shelf.title_version += 1;
                false
            }
        }
        ShelfEdit::Trash { base, trashed } if shelf.trashed != trashed => {
            if base != shelf.trash_version {
                true
            } else {
                shelf.trashed = trashed;
                shelf.trash_version += 1;
                false
            }
        }
        _ => false,
    };
    if shelf != before {
        query("UPDATE books SET shelf=$2 WHERE id=$1")
            .bind(&id)
            .bind(serde_json::to_value(&shelf)?)
            .execute(&mut *tx)
            .await?;
        publish(&mut tx, &id).await?;
    }
    tx.commit().await?;
    Ok((
        if conflict {
            StatusCode::CONFLICT
        } else {
            StatusCode::OK
        },
        Json(shelf),
    ))
}

async fn list_marks(State(s): State<Shared>, Path(id): Path<String>) -> Api<Json<Vec<Value>>> {
    Ok(Json(
        query_scalar("SELECT body FROM marks WHERE book=$1 ORDER BY mark_id")
            .bind(id)
            .fetch_all(&s.pool)
            .await?,
    ))
}
async fn save_mark(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Json(m): Json<Mark>,
) -> Api<StatusCode> {
    let b = book(&s, &id).await?;
    if Uuid::parse_str(&m.id).is_err() || !valid_pos(&b.meta, m.position) || m.label.len() > 512 {
        return Err(BAD);
    }
    let mut tx = s.pool.begin().await?;
    lock(&mut tx).await?;
    // A removed ID cannot be restored by an older offline client.
    let inserted = query(
        "INSERT INTO marks(book,mark_id,body) VALUES($1,$2,$3)
        ON CONFLICT(book,mark_id) DO UPDATE SET body=excluded.body
        WHERE NOT (marks.body->>'deleted')::boolean AND (excluded.body->>'deleted')::boolean",
    )
    .bind(&id)
    .bind(&m.id)
    .bind(serde_json::to_value(&m)?)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() > 0 {
        publish(&mut tx, &id).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AfterAnnotation {
    #[serde(default)]
    after: String,
}

async fn list_annotations(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Query(q): Query<AfterAnnotation>,
) -> Api<Json<Vec<Value>>> {
    if !valid_id(&id) || (!q.after.is_empty() && Uuid::parse_str(&q.after).is_err()) {
        return Err(BAD);
    }
    Ok(Json(query_scalar("SELECT body FROM annotations WHERE book=$1 AND annotation_id>$2 ORDER BY annotation_id LIMIT $3")
        .bind(id).bind(q.after).bind(PAGE_SIZE).fetch_all(&s.pool).await?))
}

async fn save_annotations(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Json(batch): Json<Vec<Annotation>>,
) -> Api<StatusCode> {
    if !valid_id(&id) || batch.is_empty() || batch.len() > PAGE_SIZE as usize {
        return Err(BAD);
    }
    let b = book(&s, &id).await?;
    if matches!(b.meta.format.as_str(), "zip" | "cbz")
        || batch
            .iter()
            .any(|a| Uuid::parse_str(&a.id).is_err() || !a.valid(b.meta.parts))
    {
        return Err(BAD);
    }
    let mut tx = s.pool.begin().await?;
    lock(&mut tx).await?;
    let mut changed = false;
    for a in batch {
        // Annotation versions are immutable. A tombstone always wins a replay.
        changed |= query("INSERT INTO annotations(book,annotation_id,body) VALUES($1,$2,$3)
            ON CONFLICT(book,annotation_id) DO UPDATE SET body=excluded.body
            WHERE NOT (annotations.body->>'deleted')::boolean AND (excluded.body->>'deleted')::boolean")
            .bind(&id).bind(&a.id).bind(serde_json::to_value(&a)?)
            .execute(&mut *tx).await?.rows_affected()>0;
    }
    if changed {
        publish(&mut tx, &id).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let token = env::var("RIME_TOKEN")
        .or_else(|_| env::var("RREAD_TOKEN"))
        .context("set RIME_TOKEN to a private random secret")?;
    ensure!(
        token.len() >= 32 && token.bytes().all(|x| x.is_ascii_graphic()),
        "RIME_TOKEN must have at least 32 printable non-space ASCII characters"
    );
    let dir = env::var_os("RIME_DATA")
        .or_else(|| env::var_os("RREAD_DATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let old = PathBuf::from("rread-data");
            let current = PathBuf::from("rime-data");
            if old.is_dir() && !current.exists() {
                old
            } else {
                current
            }
        });
    std::fs::create_dir_all(&dir)?;
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&env::var("DATABASE_URL")?)
        .await?;
    Migrator {
        migrations: vec![
            Migration::new(
                1,
                "library".into(),
                MigrationType::Simple,
                include_str!("../migrations/0001_library.sql").into(),
                false,
            ),
            Migration::new(
                2,
                "shelf".into(),
                MigrationType::Simple,
                include_str!("../migrations/0002_shelf.sql").into(),
                false,
            ),
            Migration::new(
                3,
                "annotations".into(),
                MigrationType::Simple,
                include_str!("../migrations/0003_annotations.sql").into(),
                false,
            ),
        ]
        .into(),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await?;
    query("INSERT INTO library(server_id) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(Uuid::new_v4().to_string())
        .execute(&pool)
        .await?;
    let server = query_scalar("SELECT server_id FROM library WHERE singleton")
        .fetch_one(&pool)
        .await?;
    let s = Arc::new(App {
        pool,
        dir,
        server,
        key: Sha256::digest(token).into(),
        writer: tokio::sync::Mutex::new(()),
    });
    let router = Router::new()
        .route("/v1/books", get(catalog).post(files::begin))
        .route(
            "/v1/books/{id}/blocks/{n}",
            get(files::download).put(files::upload),
        )
        .route("/v1/books/{id}/shelf", put(edit_shelf))
        .route("/v1/books/{id}/progress", put(advance))
        .route("/v1/books/{id}/marks", get(list_marks).put(save_mark))
        .route(
            "/v1/books/{id}/annotations",
            get(list_annotations).put(save_annotations),
        )
        .layer(DefaultBodyLimit::max(BLOCK))
        .layer(middleware::from_fn_with_state(s.clone(), authorize))
        .route("/health", get(|| async { "ok" }))
        .with_state(s);
    let listener = tokio::net::TcpListener::bind(
        env::var("RIME_BIND")
            .or_else(|_| env::var("RREAD_BIND"))
            .unwrap_or_else(|_| "127.0.0.1:8686".into()),
    )
    .await?;
    println!("Rime listening on {}", listener.local_addr()?);
    axum::serve(listener, router).await?;
    Ok(())
}
