//! The viewport and annotations use stable UTF-16 source positions. Convert
//! to display byte indices only at the boundaries of the selected run.
use super::*;
use crate::search::byte;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
type Pos = Location;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    anchor: Pos,
    head: Pos,
}

impl Selection {
    fn range(self) -> Range<Pos> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub(crate) fn span(self) -> TextRange {
        let bounds = self.range();
        TextRange {
            start: bounds.start,
            end: bounds.end,
        }
    }

    pub(crate) fn from_span(span: TextRange) -> Self {
        Self {
            anchor: span.start,
            head: span.end,
        }
    }

    pub(crate) fn in_line(self, line: &Line) -> Option<Range<usize>> {
        let range = self.range();
        if range.end <= line.at || range.start.part > line.at.part || line.text.is_empty() {
            return None;
        }
        let edge = |pos: Pos| {
            if pos <= line.at {
                0
            } else if pos.part > line.at.part {
                line.text.len()
            } else {
                byte(&line.text, (pos.offset - line.at.offset) as usize)
            }
        };
        let bytes = edge(range.start)..edge(range.end);
        (!bytes.is_empty()).then_some(bytes)
    }

    pub(crate) fn append(
        self,
        parts: &[(u32, String)],
        toc: &rime_core::Outline,
        out: &mut String,
    ) {
        for (part, body) in parts {
            let span = self.span();
            if *part < span.start.part || *part > span.end.part {
                continue;
            }
            let from = if *part == span.start.part {
                byte(body, span.start.offset as usize)
            } else {
                0
            };
            let to = if *part == span.end.part {
                byte(body, span.end.offset as usize)
            } else {
                body.len()
            };
            let bytes = from..to;
            if bytes.is_empty() {
                continue;
            }
            // Internal storage boundaries can split a paragraph. Only a real
            // chapter break without an existing newline needs a separator.
            if !out.is_empty()
                && !out.ends_with('\n')
                && !body.starts_with('\n')
                && toc.items[toc.index(*part)].0 == *part
            {
                out.push('\n');
            }
            out.push_str(&body[bytes]);
        }
    }

    pub(crate) fn read(self, db: &Library, id: &str, toc: &rime_core::Outline) -> Result<String> {
        let range = self.range();
        let mut out = String::new();
        for start in (range.start.part..=range.end.part).step_by(12) {
            let parts = db.text_window(id, start..(start + 12).min(range.end.part + 1))?;
            self.append(&parts, toc, &mut out);
        }
        Ok(out)
    }
}

struct Hit {
    caret: Pos,
    glyph: Option<Pos>,
}

pub(super) struct Drag {
    start: Point<Pixels>,
    toggle_on_click: bool,
    annotation: Option<TextRange>,
    moved: bool,
    scrolling: bool,
}

impl Flow {
    pub(crate) fn selected(&self) -> Option<Selection> {
        self.selection.filter(|s| s.anchor != s.head)
    }

    pub(crate) fn select_span(&mut self, span: TextRange) {
        self.clear_selection();
        self.selection = Some(Selection::from_span(span));
    }

    pub(crate) fn clear_selection(&mut self) {
        self.copy_menu = None;
        self.selection = None;
        self.drag = None;
    }

    // The uniform list lays out the visible lines from these same bounds.
    // Shape only the row under the pointer, including its heading style.
    fn hit(&self, point: Point<Pixels>, window: &Window) -> Option<Hit> {
        let scroll = self.scroll();
        let bounds = scroll.bounds();
        if self.rows.is_empty() || bounds.size.height < px(1.) {
            return None;
        }
        let y = point.y.clamp(bounds.top(), bounds.bottom() - px(0.5));
        let index = ((y - bounds.top() - scroll.offset().y) / self.line_height).floor() as usize;
        let line = &self.rows[index.min(self.rows.len() - 1)];
        let at = |i| Pos {
            part: line.at.part,
            offset: line.at.offset + line.text[..i].encode_utf16().count() as u32,
        };
        if index >= self.rows.len() || line.text.is_empty() {
            return Some(Hit {
                caret: at(line.text.len()),
                glyph: None,
            });
        }
        let mut run = window.text_style().to_run(line.text.len());
        run.font = self.font.clone();
        if line.heading {
            run.font.weight = FontWeight::SEMIBOLD;
        }
        let layout = window.text_system().layout_line(
            line.text.clone(),
            line.font_size(self.size),
            &[run],
            None,
        );
        let x = point.x - (bounds.center().x - self.width * 0.5) - line.indent;
        if x < px(0.) || x >= layout.width {
            return Some(Hit {
                caret: at(if x < px(0.) { 0 } else { line.text.len() }),
                glyph: None,
            });
        }
        let raw = layout.index_for_x(x).unwrap_or(0);
        // Avoid splitting combining marks, emoji sequences and surrogate pairs.
        let (start, grapheme) = line
            .text
            .grapheme_indices(true)
            .find(|(i, g)| *i + g.len() > raw)?;
        let end = start + grapheme.len();
        let mid = (layout.x_for_index(start) + layout.x_for_index(end)) * 0.5;
        Some(Hit {
            caret: at(if x < mid { start } else { end }),
            glyph: bounds.contains(&point).then_some(at(start)),
        })
    }

    fn word_or_paragraph(&self, glyph: Pos, paragraph: bool) -> Selection {
        let body = &self.source.parts[(glyph.part - self.source.parts[0].0) as usize].1;
        let i = byte(body, glyph.offset as usize);
        let mut start = body[..i].rfind('\n').map_or(0, |n| n + 1);
        let mut end = body[i..].find(['\r', '\n']).map_or(body.len(), |n| i + n);
        if !paragraph
            && let Some((offset, word)) = body[start..end]
                .split_word_bound_indices()
                .find(|(a, s)| start + a + s.len() > i)
        {
            start += offset;
            end = start + word.len();
        }
        Selection {
            anchor: Pos {
                offset: body[..start].encode_utf16().count() as u32,
                ..glyph
            },
            head: Pos {
                offset: body[..end].encode_utf16().count() as u32,
                ..glyph
            },
        }
    }
}

impl Reader {
    pub(crate) fn select_chapter(&mut self, cx: &mut Context<Self>) {
        let (Some(flow), Some(r)) = (&mut self.flow, &self.reading) else {
            return;
        };
        let current = r.toc.index(r.page.position.part);
        let first = r.toc.items[current].0;
        let next = r
            .toc
            .items
            .get(current + 1)
            .map_or(r.book.parts, |entry| entry.0);
        flow.clear_selection();
        flow.selection = Some(Selection {
            anchor: Pos {
                part: first,
                offset: 0,
            },
            head: Pos {
                part: next - 1,
                offset: flow
                    .source
                    .parts
                    .iter()
                    .find(|(part, _)| *part == next - 1)
                    .map_or(u32::MAX, |(_, body)| body.encode_utf16().count() as u32),
            },
        });
        cx.notify();
    }

    pub(crate) fn use_text(
        &mut self,
        intent: tools::Intent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(flow), Some(r)) = (&mut self.flow, &self.reading) else {
            return;
        };
        let Some(selection) = flow.selected() else {
            return;
        };
        let point = flow.copy_menu.take().unwrap_or_else(|| w.mouse_position());
        cx.notify();
        let range = selection.range();
        let parts = &flow.source.parts;
        if range.start.part >= parts[0].0 && range.end.part <= parts.last().unwrap().0 {
            let mut text = String::new();
            selection.append(parts, &r.toc, &mut text);
            self.receive_text(intent, text, point, cx);
            return;
        }
        // A long selection can extend beyond the sliding prefetch window.
        // Fetch those parts only on copy, without pinning them during scrolling.
        let root = self.root.clone();
        let id = r.book.id.clone();
        let toc = r.toc.clone();
        let identity = Rc::downgrade(&flow.handle.0);
        let task =
            cx.background_spawn(async move { selection.read(&Library::open(root)?, &id, &toc) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                let Some(flow) = &s.flow else { return };
                if !identity.ptr_eq(&Rc::downgrade(&flow.handle.0))
                    || flow.selected() != Some(selection)
                {
                    return;
                }
                match result {
                    Ok(text) => s.receive_text(intent, text, point, cx),
                    Err(e) => {
                        s.notice = format!("无法复制正文 · {e:#}");
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn text_down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.tools.query.blur();
        let Some(flow) = &mut self.flow else { return };
        let Some(hit) = flow.hit(e.position, w) else {
            return;
        };
        let selected = flow.selected();
        let annotation = hit.glyph.and_then(|glyph| {
            self.reading
                .as_ref()?
                .annotations
                .iter()
                .rev()
                .find(|a| a.entry.range.start <= glyph && glyph < a.entry.range.end)
                .map(|a| a.entry.range)
        });
        flow.copy_menu = None;
        flow.drag = None;
        if e.button == MouseButton::Right {
            if let Some(glyph) = hit.glyph
                && !selected.is_some_and(|s| s.range().contains(&glyph))
            {
                flow.selection = Some(
                    annotation
                        .map(Selection::from_span)
                        .unwrap_or_else(|| flow.word_or_paragraph(glyph, false)),
                );
            }
            if flow.selected().is_some() {
                flow.copy_menu = Some(e.position);
            }
        } else if e.click_count >= 2
            && let Some(glyph) = hit.glyph
        {
            flow.selection = Some(flow.word_or_paragraph(glyph, e.click_count >= 3));
            flow.copy_menu = Some(e.position);
        } else {
            let anchor = flow
                .selection
                .filter(|_| e.modifiers.shift)
                .map_or(hit.caret, |s| s.anchor);
            flow.selection = Some(Selection {
                anchor,
                head: hit.caret,
            });
            flow.drag = Some(Drag {
                start: e.position,
                annotation: annotation.filter(|_| !e.modifiers.shift),
                toggle_on_click: selected.is_none()
                    && hit.glyph.is_none()
                    && !e.modifiers.shift
                    && !e.first_mouse
                    && e.click_count == 1,
                moved: false,
                scrolling: false,
            });
        }
        cx.notify();
    }

    pub(crate) fn text_move(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(flow) = &mut self.flow else { return };
        if !e.dragging() {
            flow.drag = None;
            return;
        }
        let Some(drag) = &mut flow.drag else { return };
        if !drag.moved && !moved(drag.start, e.position) {
            return;
        }
        drag.moved = true;
        if !drag.scrolling {
            drag.scrolling = true;
            cx.on_next_frame(w, Self::scroll_drag);
        }
        self.extend_selection(e.position, w, cx);
    }

    fn extend_selection(&mut self, p: Point<Pixels>, w: &Window, cx: &mut Context<Self>) {
        let Some(flow) = &mut self.flow else { return };
        if let Some(hit) = flow.hit(p, w)
            && let Some(s) = &mut flow.selection
            && s.head != hit.caret
        {
            s.head = hit.caret;
            cx.notify();
        }
    }

    fn scroll_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(flow) = &mut self.flow else { return };
        let handle = flow.scroll();
        let Some(drag) = &mut flow.drag else { return };
        drag.scrolling = false;
        let p = window.mouse_position();
        let bounds = handle.bounds();
        if bounds.size.height < px(24.) {
            return;
        }
        let y = p.y.clamp(bounds.top() + px(12.), bounds.bottom() - px(12.));
        let delta = ((p.y - y) * 0.45).clamp(-flow.line_height, flow.line_height);
        let offset = (handle.offset().y - delta).clamp(-handle.max_offset().y, px(0.));
        if offset != handle.offset().y {
            handle.set_offset(point(px(0.), offset));
            drag.scrolling = true;
            self.extend_selection(p, window, cx);
            cx.on_next_frame(window, Self::scroll_drag);
            cx.notify();
        }
    }

    pub(crate) fn text_up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.flow.as_mut().and_then(|f| f.drag.take()) else {
            return;
        };
        if drag.moved || moved(drag.start, e.position) {
            self.extend_selection(e.position, w, cx);
        } else if let Some(span) = drag.annotation {
            self.flow.as_mut().unwrap().select_span(span);
        } else if drag.toggle_on_click {
            let action = if self.appearance.turn != Turn::Scroll {
                let rect = self.flow.as_ref().unwrap().scroll().bounds();
                let x = (e.position.x - rect.left()) / rect.size.width;
                if x < 0.24 {
                    Action::Prev
                } else if x > 0.76 {
                    Action::Next
                } else {
                    Action::FocusMode
                }
            } else {
                Action::FocusMode
            };
            self.perform(action, w, cx);
            return;
        }
        if let Some(flow) = &mut self.flow
            && flow.selected().is_some()
        {
            flow.copy_menu = Some(e.position);
            cx.notify();
        }
    }
}

fn moved(a: Point<Pixels>, b: Point<Pixels>) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) > px(2.)
}

#[cfg(test)]
mod tests {
    use super::{Line, Pos, Selection};
    use anyhow::Result;
    use rime_core::{Library, Location};

    #[test]
    fn partial_lines_and_combining_characters() {
        let body = "风🌊e\u{301}雪";
        let line = Line {
            at: Location {
                part: 7,
                offset: 31,
            },
            indent: gpui::px(0.),
            text: body.into(),
            heading: false,
            fraction: 0.,
        };
        let a = Pos {
            part: 7,
            offset: 32,
        };
        let b = Pos {
            part: 7,
            offset: 36,
        };
        for (anchor, head) in [(a, b), (b, a)] {
            let bytes = Selection { anchor, head }.in_line(&line).unwrap();
            assert_eq!(&body[bytes], "🌊e\u{301}");
        }
        let next = Pos { part: 8, offset: 0 };
        assert_eq!(
            Selection {
                anchor: a,
                head: next
            }
            .in_line(&line),
            Some("风".len()..body.len())
        );
        assert!(
            Selection {
                anchor: next,
                head: next
            }
            .in_line(&line)
            .is_none()
        );
    }

    #[test]
    fn copy_across_storage_windows_preserves_original_newlines() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Library::open(dir.path().join("db"))?;
        let path = dir.path().join("长文.txt");
        // A long paragraph is split in the middle and spans multiple database
        // windows. Its physical boundaries must not introduce extra newlines.
        let body = format!(
            "第一章 风\n{}\n第二章 雨\n停了。\n",
            "沿途🌿".repeat(36_000)
        );
        std::fs::write(&path, &body)?;
        let book = db.import(path)?;
        assert!(book.parts > 12);
        let outline = db.outline(&book)?;
        let p = Pos {
            part: 0,
            offset: "第一章 风\n".encode_utf16().count() as u32,
        };
        let q = Pos {
            part: book.parts - 1,
            offset: "第二章 雨\n停".encode_utf16().count() as u32,
        };
        let selected = Selection { anchor: q, head: p }.read(&db, &book.id, &outline)?;
        assert_eq!(
            selected,
            body.trim_start_matches("第一章 风\n")
                .trim_end_matches("了。\n")
        );
        assert_eq!(db.book(&book.id)?.position, book.position);
        Ok(())
    }
}
