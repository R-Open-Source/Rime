//! Continuous reading. Only neighboring sections are resident. Layout rows are
//! ephemeral and the saved anchor is always in the original UTF-16 text.
use super::*;
use std::rc::Rc;

mod selection;
pub(crate) use selection::Selection;

const MIN_NEIGHBORS: u32 = 4;
const MAX_NEIGHBORS: u32 = 192;
const SIDE_BYTES: usize = 12 * 1024;

pub(super) struct Source {
    parts: Vec<(u32, String)>,
    total: u32,
    center: u32,
}

impl Source {
    pub fn read(db: &Library, book: &Book, part: u32) -> Result<Self> {
        // A fixed chapter count can fit entirely on screen in an anthology.
        // Extend only the short side, in small batches, without reading the book.
        let mut parts = Vec::new();
        for forward in [false, true] {
            let available = if forward { book.parts - part - 1 } else { part }.min(MAX_NEIGHBORS);
            let mut count = 0;
            let mut bytes = 0;
            while count < available && (count < MIN_NEIGHBORS || bytes < SIDE_BYTES) {
                let step = if count == 0 { MIN_NEIGHBORS } else { 8 };
                let end = (count + step).min(available);
                let range = if forward {
                    part + count + 1..part + end + 1
                } else {
                    part - end..part - count
                };
                let mut batch = db.text_window(&book.id, range)?;
                if !forward {
                    batch.reverse();
                }
                for item in batch {
                    bytes += item.1.len();
                    parts.push(item);
                    count += 1;
                    if count >= MIN_NEIGHBORS && bytes >= SIDE_BYTES {
                        break;
                    }
                }
            }
            if !forward {
                parts.reverse();
                parts.extend(db.text_window(&book.id, part..part + 1)?);
            }
        }
        Ok(Self {
            parts,
            total: book.parts,
            center: part,
        })
    }

    pub fn offset_at(&self, fraction: f32) -> u32 {
        use unicode_segmentation::UnicodeSegmentation;
        let text = &self.parts[(self.center - self.parts[0].0) as usize].1;
        let desired = (fraction * text.encode_utf16().count() as f32) as u32;
        let mut offset = 0;
        for cluster in text.trim_end().graphemes(true) {
            let len = cluster.encode_utf16().count() as u32;
            if offset + len > desired {
                return offset;
            }
            offset += len;
        }
        // A seek to 100% must still show the final character.
        offset.saturating_sub(
            text.trim_end()
                .graphemes(true)
                .next_back()
                .map_or(0, |c| c.encode_utf16().count() as u32),
        )
    }

    pub fn fraction(&self, at: Location) -> f32 {
        let units = self.parts[(at.part - self.parts[0].0) as usize]
            .1
            .encode_utf16()
            .count();
        (at.part as f32 + at.offset as f32 / units.max(1) as f32) / self.total as f32
    }

    fn needs_more(&self, part: u32) -> bool {
        let first = self.parts[0].0;
        let last = self.parts.last().unwrap().0;
        first > 0 && part <= first + (self.center - first) / 2
            || last + 1 < self.total && part >= last - (last - self.center) / 2
    }
}

pub(super) struct Line {
    pub at: Location,
    pub text: SharedString,
    pub heading: bool,
    pub indent: Pixels,
    fraction: f32,
}

impl Line {
    pub fn font_size(&self, size: i32) -> Pixels {
        px(size as f32 + if self.heading { 5. } else { 0. })
    }
}

pub(super) struct Flow {
    selection: Option<selection::Selection>,
    drag: Option<selection::Drag>,
    pub copy_menu: Option<Point<Pixels>>,
    source: Source,
    pub rows: Rc<Vec<Line>>,
    pub handle: UniformListScrollHandle,
    pub line_height: Pixels,
    pub font: Font,
    pub width: Pixels,
    size: i32,
    style: (Face, bool, bool),
    pub outgoing: Option<(Rc<Vec<Line>>, Pixels)>,
    y: Pixels,
    tail_anchor: usize,
    height_hint: Pixels,
    loading: bool,
    replace: Option<Source>,
}

impl Flow {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            selection: None,
            drag: None,
            copy_menu: None,
            rows: Rc::new(Vec::new()),
            handle: UniformListScrollHandle::new(),
            line_height: px(0.),
            font: font(".SystemUIFont"),
            width: px(0.),
            size: 0,
            style: (Face::Serif, false, false),
            outgoing: None,
            y: px(0.),
            tail_anchor: 0,
            height_hint: px(0.),
            loading: false,
            replace: None,
        }
    }

    pub(crate) fn scroll(&self) -> ScrollHandle {
        self.handle.0.borrow().base_handle.clone()
    }

    fn rewrap(
        &mut self,
        reading: &Reading,
        width: Pixels,
        font_size: i32,
        height: Pixels,
        cx: &App,
    ) {
        // Width changes reflow the same source position. A sliding prefetch
        // additionally keeps the fractional line displacement of the gesture.
        let intra = if self.line_height > px(0.) {
            f32::from(self.y).rem_euclid(f32::from(self.line_height)) / f32::from(self.line_height)
        } else {
            0.
        };
        self.width = width;
        self.size = font_size;
        self.line_height = height;
        let mut plain = cx
            .text_system()
            .line_wrapper(self.font.clone(), px(font_size as f32));
        let mut heading_font = self.font.clone();
        heading_font.weight = FontWeight::SEMIBOLD;
        let mut titles = cx
            .text_system()
            .line_wrapper(heading_font, px(font_size as f32 + 5.));
        let mut rows = Vec::new();
        for (i, (part, body)) in self.source.parts.iter().enumerate() {
            let index = reading.toc.index(*part);
            let (first, label) = &reading.toc.items[index];
            let units = body.encode_utf16().count().max(1) as f32;
            let mut offset = 0u32;
            let mut push = |offset: u32, indent: Pixels, value: &str, heading: bool| {
                rows.push(Line {
                    at: Location {
                        part: *part,
                        offset,
                    },
                    indent,
                    text: value.into(),
                    heading,
                    fraction: (*part as f32 + offset as f32 / units) / self.source.total as f32,
                });
            };
            if i > 0 && first == part {
                push(0, px(0.), "", false);
            }
            for chunk in body.split_inclusive('\n') {
                let line = chunk.trim_end_matches(['\n', '\r']);
                let heading = offset == 0 && first == part && line.trim() == label;
                if offset > 0 && self.style.2 && !line.is_empty() {
                    push(offset, px(0.), "", false);
                }
                let indent = if self.style.1 && !heading && !line.starts_with(char::is_whitespace) {
                    px(font_size as f32 * 2.).min(width * 0.36)
                } else {
                    px(0.)
                };
                let wrapper = if heading { &mut titles } else { &mut plain };
                let first_break = if indent > px(0.) {
                    wrapper
                        .wrap_line(
                            &[LineFragment::text(line)],
                            width - indent - px(4.),
                            IndentAdjustment::NoIndent,
                        )
                        .next()
                        .map(|b| b.ix)
                        .unwrap_or(line.len())
                } else {
                    0
                };
                let mut start = offset;
                if first_break > 0 {
                    let value = &line[..first_break];
                    push(start, indent, value, heading);
                    start += value.encode_utf16().count() as u32;
                }
                if first_break < line.len() || line.is_empty() {
                    let rest = &line[first_break..];
                    let fragments = [LineFragment::text(rest)];
                    let breaks =
                        wrapper.wrap_line(&fragments, width - px(4.), IndentAdjustment::NoIndent);
                    let mut from = 0;
                    for to in breaks.map(|b| b.ix).chain(std::iter::once(rest.len())) {
                        let value = &rest[from..to];
                        push(start, px(0.), value, heading);
                        start += value.encode_utf16().count() as u32;
                        from = to;
                    }
                }
                offset += chunk.encode_utf16().count() as u32;
            }
        }
        let at = reading.page.position;
        let wanted = rows
            .partition_point(|r| (r.at.part, r.at.offset) <= (at.part, at.offset))
            .saturating_sub(1);
        // Allow a last chapter shorter than a viewport to land at its
        // heading. A bookmark even closer to the end must remain exact too.
        self.tail_anchor = if self.source.parts.last().unwrap().0 + 1 == self.source.total {
            let last = self.source.total - 1;
            let title = rows
                .partition_point(|row| (row.at.part, row.at.offset) <= (last, 0))
                .saturating_sub(1);
            title.max(wanted)
        } else {
            0
        };
        self.rows = Rc::new(rows);
        self.y = height * (wanted as f32 + intra);
        self.scroll().set_offset(point(px(0.), -self.y));
    }

    /// Detect a native wheel, touchpad or keyboard move. Rewrapping and
    /// prefetch by themselves must never mark later content as read.
    fn observe(&mut self, reading: &mut Reading) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        let handle = self.scroll();
        let y = -handle.offset().y;
        if y == self.y {
            return false;
        }
        self.y = y;
        self.copy_menu = None;
        let ix = ((y / self.line_height).floor() as usize).min(self.rows.len() - 1);
        let row = &self.rows[ix];
        let end = self.rows.last().unwrap().at.part + 1 == self.source.total
            && handle.max_offset().y > px(0.)
            && y >= handle.max_offset().y - px(1.);
        let at = row.at;
        let fraction = if end { 1. } else { row.fraction };
        if reading.page.position == at && reading.page.fraction == fraction {
            return false;
        }
        reading.page.position = at;
        reading.page.label = reading.toc.label(at.part).to_owned();
        reading.page.fraction = fraction;
        reading.page.text = self.rows[ix..]
            .iter()
            .take(4)
            .map(|r| r.text.as_ref())
            .collect();
        reading.book.position = at;
        reading.book.progress = fraction;
        reading.book.section = reading.page.label.clone();
        reading.book.dirty = true;
        true
    }

    // At rest the bottom edge falls between lines. Wheel gestures still
    // move by individual pixels, and page navigation advances whole lines.
    pub fn bottom_gap(&self) -> Pixels {
        px(f32::from(self.height_hint) % f32::from(self.line_height))
    }

    pub fn row_count(&self) -> usize {
        let visible = (self.height_hint / self.line_height).floor() as usize;
        self.rows.len().max(self.tail_anchor + visible)
    }
}

impl Reader {
    pub(super) fn move_text(&mut self, amount: i32, page: bool, cx: &mut Context<Self>) {
        let Some(flow) = &mut self.flow else { return };
        let handle = flow.scroll();
        let step = if page {
            let overlap = if self.appearance.turn == Turn::Scroll {
                flow.line_height
            } else {
                px(0.)
            };
            (handle.bounds().size.height - overlap).max(flow.line_height)
        } else {
            flow.line_height
        };
        let y = (handle.offset().y - step * amount as f32).clamp(-handle.max_offset().y, px(0.));
        if self.appearance.turn != Turn::Scroll
            && y != handle.offset().y
            && !cx.is_test()
            && !cx.reduce_motion()
        {
            flow.outgoing = Some((flow.rows.clone(), handle.offset().y));
            self.motion.flip(amount.signum());
        }
        handle.set_offset(point(px(0.), y));
        cx.notify();
    }

    pub(super) fn prepare_flow(&mut self, w: &Window, cx: &mut Context<Self>) {
        let panel = self.panel_visible();
        let available = self.available_width();
        let (Some(flow), Some(r)) = (&mut self.flow, &mut self.reading) else {
            return;
        };
        let old_part = r.page.position.part;
        let changed = flow.observe(r);
        let changed_part = r.page.position.part != old_part;
        if self.motion.shift == 0. {
            flow.outgoing = None;
        }
        // Hidden controls leave 24 px on either side. Shown controls leave
        // a 60 px titlebar and 16 px of space above the first line.
        let chrome = 48. + (60. + 16. + ui::FOOTER_HEIGHT - 48.) * self.motion.bars();
        let viewport = (w.viewport_size().height - px(chrome)).max(px(1.));
        if flow.height_hint != viewport
            && !flow.rows.is_empty()
            && flow.source.parts.last().unwrap().0 + 1 == flow.source.total
        {
            // Gaining vertical space at the end must not pull the anchor backward.
            flow.tail_anchor = flow
                .tail_anchor
                .max((flow.y / flow.line_height).ceil() as usize);
        }
        flow.height_hint = viewport;
        let anchor = r.page.position;
        let font_size = self.appearance.font;
        let height = px((font_size as f32 * self.appearance.spacing).round());
        let width = px((available - 2. * self.appearance.margin_for(available)).max(120.));
        let style = (
            self.appearance.face,
            self.appearance.indent,
            self.appearance.paragraph_gap,
        );
        let replace = flow.replace.take();
        let updated = replace.is_some();
        if let Some(next) = replace
            && next.parts.iter().any(|p| p.0 == anchor.part)
        {
            flow.source = next;
        }
        if updated
            || flow.width != width
            || flow.size != font_size
            || flow.line_height != height
            || flow.style != style
        {
            flow.font = font(self.appearance.font_family());
            flow.style = style;
            flow.rewrap(r, width, font_size, height, cx);
        }
        if !flow.loading && self.notice.is_empty() && flow.source.needs_more(anchor.part) {
            flow.loading = true;
            let root = self.root.clone();
            let book = r.book.clone();
            let identity = Rc::downgrade(&flow.handle.0);
            let read = cx.background_spawn(async move {
                Source::read(&Library::open(root)?, &book, anchor.part)
            });
            cx.spawn(async move |this, cx| {
                let result = read.await;
                this.update(cx, |s, cx| {
                    let Some(flow) = &mut s.flow else { return };
                    if !identity.ptr_eq(&Rc::downgrade(&flow.handle.0)) {
                        return;
                    }
                    flow.loading = false;
                    match result {
                        Ok(data) => flow.replace = Some(data),
                        Err(e) => s.notice = format!("下一段暂未载入 · {e:#}"),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        if changed {
            if panel
                && changed_part
                && let Some(reader) = self.reading.as_ref()
            {
                self.reveal_chapter(reader);
            }
            self.save_scrolled(cx);
        }
    }
}
