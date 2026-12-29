//! Rime is a managed Reign service. Only authenticated reverse Route calls reach it.
mod files;
mod store;
use reign_service::{
    Bootstrap, CallContext,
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
    store: Arc<store::Store>,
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
        let db = self.store.clone();
        let cancel = call.cancelled.clone();
        let response = tokio::task::spawn_blocking(move || {
            let _slots = (slot, personal);
            db.handle(&namespace, &call.open.operation, &data, &cancel)
        })
        .await
        .map_err(|_| Code::Internal)?
        .map_err(|e| e.downcast_ref::<Code>().copied().unwrap_or(Code::Internal))?;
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
        store: Arc::new(store::Store::open(&bootstrap.data_dir)?),
        workers: Arc::new(Semaphore::new(12)),
        spaces: Mutex::default(),
    };
    bootstrap.serve(Arc::new(service)).await
}

#[cfg(test)]
mod tests;
