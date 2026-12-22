//! Content-addressed storage, one writer per process. Run a single server per data directory.
use super::*;
use axum::{body::Bytes, http::HeaderMap};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
};
use tokio::task::spawn_blocking;

fn checksum(path: &std::path::Path) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}
async fn ready(s: &App, id: &str) -> Api<Json<Upload>> {
    let mut tx = s.pool.begin().await?;
    lock(&mut tx).await?;
    let size: i64 =
        query_scalar("UPDATE books SET ready=true WHERE id=$1 RETURNING (meta->>'bytes')::bigint")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    publish(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(Upload {
        ready: true,
        offset: size as u64,
    }))
}
pub async fn begin(State(s): State<Shared>, Json(m): Json<Meta>) -> Api<Json<Upload>> {
    if !m.valid() {
        return Err(BAD);
    }
    let _permit = s.writer.lock().await;
    let id = &m.id;
    let mut tx = s.pool.begin().await?;
    lock(&mut tx).await?;
    if query("INSERT INTO books(id,meta) VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(id)
        .bind(serde_json::to_value(&m)?)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0
    {
        publish(&mut tx, id).await?;
    }
    tx.commit().await?;
    let existing = book(&s, id).await?;
    if existing.meta.bytes != m.bytes || existing.meta.parts != m.parts {
        return Err(CONFLICT);
    }
    if s.dir.join(id).is_file() {
        if existing.ready {
            return Ok(Json(Upload {
                ready: true,
                offset: m.bytes,
            }));
        }
        return ready(&s, id).await;
    }
    let partial = s.dir.join(format!("{id}.part"));
    let mut offset = match fs::metadata(&partial) {
        Ok(meta) => meta.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e.into()),
    };
    if offset > 0 && (offset % BLOCK as u64 != 0 || offset >= m.bytes) {
        // A crash may interrupt a block write or leave a whole unverified partial.
        offset = (offset.min(m.bytes - 1) / BLOCK as u64) * BLOCK as u64;
        OpenOptions::new()
            .write(true)
            .open(partial)?
            .set_len(offset)?;
    }
    Ok(Json(Upload {
        ready: false,
        offset,
    }))
}
pub async fn upload(
    State(s): State<Shared>,
    Path((id, n)): Path<(String, u64)>,
    headers: HeaderMap,
    wire: Bytes,
) -> Api<Json<Upload>> {
    if !valid_id(&id) {
        return Err(BAD);
    }
    let _permit = s.writer.lock().await;
    let b = book(&s, &id).await?;
    let length = b.meta.block_len(n).ok_or(BAD)?;
    if b.ready && s.dir.join(&id).is_file() {
        return Ok(Json(Upload {
            ready: true,
            offset: b.meta.bytes,
        }));
    }
    let dir = s.dir.clone();
    let hash = id.clone();
    let offset = spawn_blocking(move || -> Api<u64> {
        let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).ok_or(BAD);
        let data = decode(h("x-codec")?, &wire, length, h("x-sha256")?).map_err(|_| BAD)?;
        let path = dir.join(format!("{hash}.part"));
        let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
        let start = f.metadata()?.len();
        if start != n * BLOCK as u64 {
            return Err(CONFLICT);
        }
        f.write_all(&data)?;
        f.sync_data()?;
        let end = start + data.len() as u64;
        drop(f);
        if end == b.meta.bytes {
            if checksum(&path)? != hash {
                fs::remove_file(path)?;
                return Err(Error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "file digest mismatch",
                ));
            }
            fs::rename(path, dir.join(hash))?;
            #[cfg(unix)]
            File::open(dir)?.sync_all()?;
        }
        Ok(end)
    })
    .await??;
    if offset == b.meta.bytes {
        ready(&s, &id).await
    } else {
        Ok(Json(Upload {
            ready: false,
            offset,
        }))
    }
}
pub async fn download(
    State(s): State<Shared>,
    Path((id, n)): Path<(String, u64)>,
) -> Api<Response> {
    if !valid_id(&id) {
        return Err(BAD);
    }
    let b = book(&s, &id).await?;
    if !b.ready {
        return Err(MISSING);
    }
    let len = b.meta.block_len(n).ok_or(BAD)?;
    let path = s.dir.join(id);
    spawn_blocking(move || -> Api<Response> {
        let mut f = File::open(path)?;
        f.seek(SeekFrom::Start(n * BLOCK as u64))?;
        let mut raw = vec![0u8; len];
        f.read_exact(&mut raw)?;
        let (kind, wire) = encode(&raw, b.meta.format == "txt")?;
        Ok((
            [("x-codec", kind.to_owned()), ("x-sha256", digest(&raw))],
            wire,
        )
            .into_response())
    })
    .await?
}
