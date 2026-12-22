//! Bounded cover previews. A single illustrated triptych supplies jackets for books without a cover.
use super::*;
use std::{collections::HashMap, sync::OnceLock};

#[derive(Default)]
pub struct Art {
    pub images: HashMap<String, Arc<RenderImage>>,
    pub pending: bool,
    pub(crate) skipped: std::collections::HashSet<String>,
}

pub fn design(name: &str) -> usize {
    match name {
        "末班渡船" => 0,
        "风过芦原" | "读完以后" => 1,
        "山线来信" => 2,
        _ => {
            name.bytes()
                .fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize))
                % 3
        }
    }
}
fn image_for(raw: &[u8]) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(raw))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(18000);
    limits.max_alloc = Some(96 << 20);
    reader.limits(limits);
    Some(to_bgra(reader.decode().ok()?.thumbnail(360, 540)))
}
fn to_bgra(image: image::DynamicImage) -> Arc<RenderImage> {
    let mut data = image.into_rgba8();
    for p in data.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(data)]))
}
pub fn stock(index: usize) -> Arc<RenderImage> {
    static STOCK: OnceLock<Vec<Arc<RenderImage>>> = OnceLock::new();
    STOCK.get_or_init(|| {
        let sheet = image::load_from_memory(include_bytes!("../assets/landscapes.png"))
            .expect("bundled art");
        let width = sheet.width() / 3;
        (0..3)
            .map(|i| {
                to_bgra(
                    sheet
                        .crop_imm(i * width + 3, 0, width - 6, sheet.height())
                        .thumbnail(420, 630),
                )
            })
            .collect()
    })[index]
        .clone()
}
impl Reader {
    pub(crate) fn request_covers(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if self.art.pending {
            return;
        }
        let todo: Vec<_> = ids
            .iter()
            .filter(|id| !self.art.images.contains_key(*id) && !self.art.skipped.contains(*id))
            .take(6)
            .cloned()
            .collect();
        if todo.is_empty() {
            return;
        }
        let root = self.root.clone();
        self.art.pending = true;
        let work = cx.background_spawn(async move {
            let lib = Library::open(root).ok();
            todo.into_iter()
                .map(|id| {
                    let data = lib
                        .as_ref()
                        .and_then(|l| l.book(&id).ok().and_then(|b| l.cover(&b).ok().flatten()))
                        .as_deref()
                        .and_then(image_for);
                    (id, data)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |s, cx| {
                s.art.pending = false;
                if s.art.images.len() > 36 {
                    s.art.images.retain(|id, img| {
                        if ids.contains(id) {
                            return true;
                        }
                        s.stale.push(img.clone());
                        false
                    });
                }
                for (id, image) in result {
                    if let Some(image) = image {
                        s.art.images.insert(id, image);
                    } else {
                        s.art.skipped.insert(id);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
