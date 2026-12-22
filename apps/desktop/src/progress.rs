use super::*;
use std::sync::Mutex;

#[derive(Clone)]
struct PointInBook {
    id: String,
    at: Location,
    fraction: f32,
}

/// One slot per reader. Never queue a database job for every wheel tick.
/// A turn, return to the shelf or sync waits for any older write first.
#[derive(Default, Clone)]
pub(super) struct Progress {
    pending: Arc<Mutex<Option<PointInBook>>>,
    writes: Arc<Mutex<()>>,
}
impl Progress {
    pub fn set(&self, id: &str, at: Location, fraction: f32) {
        *self.pending.lock().unwrap() = Some(PointInBook {
            id: id.into(),
            at,
            fraction,
        });
    }
    pub fn flush(&self, root: &Path) -> Result<()> {
        let _writing = self.writes.lock().unwrap();
        let Some(p) = self.pending.lock().unwrap().take() else {
            return Ok(());
        };
        if let Err(e) =
            Library::open(root).and_then(|db| db.record_position(&p.id, p.at, p.fraction, true))
        {
            self.pending.lock().unwrap().get_or_insert(p);
            return Err(e);
        }
        Ok(())
    }
}

impl Reader {
    pub(super) fn save_scrolled(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.reading.as_ref() else {
            return;
        };
        self.progress
            .set(&r.book.id, r.page.position, r.page.fraction);
        if self.flush_task.is_some() {
            return;
        }
        let progress = self.progress.clone();
        let root = self.root.clone();
        self.flush_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(220))
                .await;
            // New movement after the snapshot can schedule the next flush.
            if this
                .update(cx, |s, _| {
                    if let Some(t) = s.flush_task.take() {
                        t.detach();
                    }
                })
                .is_err()
            {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { progress.flush(&root) })
                .await;
            this.update(cx, |s, cx| {
                if let Err(err) = result {
                    s.notice = format!("进度暂未保存 · {err}");
                    cx.notify();
                } else {
                    s.schedule(cx);
                }
            })
            .ok();
        }));
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        if let Err(err) = self.progress.flush(&self.root) {
            eprintln!("rRead: could not save the final reading position: {err}");
        }
    }
}
