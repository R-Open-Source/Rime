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
use std::sync::Arc;
use tokio::sync::Semaphore;

struct Service {
    store: Arc<store::Store>,
    workers: Arc<Semaphore>,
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
        || open.idempotency_key.is_some()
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
        let slot = self
            .workers
            .clone()
            .try_acquire_owned()
            .map_err(|_| Code::Busy)?;
        let data = stream.recv().await?.ok_or(Code::InvalidArgument)?;
        if stream.recv().await?.is_some() {
            return Err(Code::InvalidArgument);
        }
        call.remaining_budget_ms()?;
        let db = self.store.clone();
        let cancel = call.cancelled.clone();
        let response = tokio::task::spawn_blocking(move || {
            let _slot = slot;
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
    };
    bootstrap.serve(Arc::new(service)).await
}

#[cfg(test)]
mod tests;
