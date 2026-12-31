//! Rime is a managed Reign service. Only authenticated reverse Route calls reach it.
mod files;
mod migrate;
mod store;
use reign_service::{
    Audit, Bootstrap, CallContext, LogEvent, LogLevel, Outcome,
    route::{
        self, Admission, Call, Code, Codec, Host, Mode, Open, Protection, SessionInfo, Stream,
    },
};
use rime_protocol::reign::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::Semaphore;

struct Service {
    store: store::Store,
    audit: Audit,
    workers: Arc<Semaphore>,
    spaces: Mutex<HashMap<String, Weak<Semaphore>>>,
}

fn authorize(open: &Open) -> route::Result<CallContext<'_>> {
    let ctx = CallContext::from_open(open)?;
    let expected = if binary(&open.operation) {
        Codec::Bytes
    } else {
        Codec::Json
    };
    if open.service_id != SERVICE
        || ctx.app_id != SERVICE
        || open.api_major != API
        || !CLIENTS.contains(&ctx.client_id)
        || scope(&open.operation) != Some(ctx.scope)
        || open.mode != Mode::Unary
        || open.codec != expected
        || open.protection != Protection::Transport
        || (open.operation == "progress.put") != open.idempotency_key.is_some()
    {
        return Err(Code::Forbidden);
    }
    Ok(ctx)
}

#[route::async_trait]
impl Host for Service {
    async fn authorize(&self, _: &SessionInfo, open: &Open) -> route::Result<Admission> {
        let ctx = authorize(open)?;
        Ok(Admission::new(ctx.request_id, open.budget_ms.min(60_000)))
    }

    async fn dispatch(&self, call: Call, stream: &mut Stream) -> route::Result<()> {
        let ctx = authorize(&call.open)?;
        let namespace = partition(ctx.issuer, ctx.sub, ctx.space_id);
        // Limit a single space before taking a shared worker. A stalled
        // uploader must not monopolize the service or allocate permanent slots.
        let personal = {
            let mut spaces = self.spaces.lock().map_err(|_| Code::Internal)?;
            spaces.retain(|_, semaphore| semaphore.strong_count() > 0);
            let limit = spaces
                .get(&namespace)
                .and_then(Weak::upgrade)
                .unwrap_or_else(|| {
                    let limit = Arc::new(Semaphore::new(4));
                    spaces.insert(namespace.clone(), Arc::downgrade(&limit));
                    limit
                });
            limit.try_acquire_owned().map_err(|_| Code::Busy)?
        };
        let slot = self
            .workers
            .clone()
            .try_acquire_owned()
            .map_err(|_| Code::Busy)?;
        let data = stream.recv().await?.ok_or(Code::InvalidArgument)?;
        if stream.recv().await?.is_some() {
            return Err(Code::InvalidArgument);
        }
        if call.open.operation == "progress.put" {
            let change: Change<rime_protocol::Progress> =
                serde_json::from_slice(&data).map_err(|_| Code::InvalidArgument)?;
            if call.open.idempotency_key.as_deref() != Some(change.value.op.as_str()) {
                return Err(Code::Conflict);
            }
        }
        call.remaining_budget_ms()?;
        let _slots = (slot, personal);
        let op = &call.open.operation;
        let start = std::time::Instant::now();
        let response = self
            .store
            .handle(&namespace, op, &data, &call.cancelled)
            .await
            .map_err(|e| e.downcast_ref::<Code>().copied().unwrap_or(Code::Internal));
        let action = match op.as_str() {
            "book.begin" => Some("book.register"),
            "block.put"
                if response.as_ref().is_ok_and(|bytes| {
                    serde_json::from_slice::<rime_protocol::Upload>(bytes)
                        .is_ok_and(|result| result.ready)
                }) =>
            {
                Some("library.import")
            }
            "block.put" if response.is_err() => Some("library.upload"),
            "progress.put" => Some("progress.write"),
            "shelf.edit" => Some(
                match serde_json::from_slice::<Change<rime_protocol::ShelfEdit>>(&data)
                    .map(|c| c.value)
                {
                    Ok(rime_protocol::ShelfEdit::Trash { trashed: true, .. }) => "book.delete",
                    Ok(rime_protocol::ShelfEdit::Trash { trashed: false, .. }) => "book.restore",
                    Ok(rime_protocol::ShelfEdit::Rename { .. }) => "book.rename",
                    Err(_) => "book.edit",
                },
            ),
            "marks.put" => Some("bookmark.write"),
            "notes.put" => Some("note.write"),
            _ => None,
        };
        if let Some(action) = action {
            let conflict = response.as_ref().is_ok_and(|bytes| match op.as_str() {
                "progress.put" => {
                    serde_json::from_slice::<rime_protocol::Reply>(bytes).is_ok_and(|r| r.conflict)
                }
                "shelf.edit" => {
                    serde_json::from_slice::<ShelfReply>(bytes).is_ok_and(|r| r.conflict)
                }
                _ => false,
            });
            let outcome = match &response {
                Ok(_) if !conflict => Outcome::Success,
                Err(Code::Forbidden | Code::InvalidArgument | Code::Conflict | Code::TooLarge)
                | Ok(_) => Outcome::Denied,
                _ => Outcome::Failure,
            };
            let audit = self.audit.record(&ctx, action, outcome).await;
            let mut log = LogEvent::new(
                if audit.is_err() {
                    LogLevel::Error
                } else {
                    LogLevel::Info
                },
                "Rime operation",
            )
            .request(&ctx, op)
            .elapsed(start.elapsed().as_millis() as u64);
            if audit.is_err() {
                log = log.error_code(Code::OutcomeUnknown.as_str());
            } else if let Err(err) = &response {
                log = log.error_code(err.as_str());
            } else if conflict {
                log = log.error_code(Code::Conflict.as_str());
            }
            let _ = log.emit();
            if audit.is_err() && response.is_ok() {
                return Err(Code::OutcomeUnknown);
            }
        }
        let response = response?;
        stream.send(response).await
    }
}

#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let bootstrap = Bootstrap::read()?;
    anyhow::ensure!(
        bootstrap.registration.service_id == SERVICE && bootstrap.registration.api_major == API,
        "Invalid Rime registration"
    );
    let service = Service {
        store: store::Store::open(&bootstrap).await?,
        audit: bootstrap.audit()?,
        workers: Arc::new(Semaphore::new(12)),
        spaces: Mutex::default(),
    };
    let previous = bootstrap.resources()?.previous;
    let service = Arc::new(service);
    bootstrap
        .serve_with_init(service.clone(), async move {
            service.store.initialize(previous).await
        })
        .await
}

#[cfg(test)]
mod tests;
