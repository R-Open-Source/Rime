//! Shared text editing for search, rename and multiline annotations. GPUI exposes
//! UTF-16 to input methods, while shaping and selections use byte offsets.
use super::*;
use std::{cell::RefCell, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct LineGeometry {
    pub bounds: Bounds<Pixels>,
    pub origin: Point<Pixels>,
    pub line: ShapedLine,
}

#[derive(Default)]
pub(super) struct Search {
    pub value: String,
    pub editing: bool,
    pub cursor: usize,
    anchor: usize,
    pub composition: Option<Range<usize>>,
    pub geometry: Rc<RefCell<Option<LineGeometry>>>,
    pub dragging: bool,
    pub multiline: bool,
    pub secret: bool,
    #[cfg(feature = "online")]
    pub login: Option<sync::Field>,
    pub lines: Rc<RefCell<Vec<(usize, LineGeometry)>>>,
    pub offset: Rc<std::cell::Cell<usize>>,
}

pub(super) fn byte(text: &str, units: usize) -> usize {
    let mut i = 0;
    for (pos, c) in text.char_indices() {
        i += c.len_utf16();
        if i > units {
            return pos;
        }
    }
    text.len()
}
impl Search {
    #[cfg(feature = "online")]
    pub fn for_login(field: sync::Field) -> Self {
        Self {
            login: Some(field),
            secret: field == sync::Field::Password,
            ..Default::default()
        }
    }
    pub fn display(&self) -> String {
        if self.secret {
            "•".repeat(self.value.chars().count())
        } else {
            self.value.clone()
        }
    }
    pub fn displayed_byte(&self, offset: usize) -> usize {
        if self.secret {
            self.value[..offset].chars().count() * '•'.len_utf8()
        } else {
            offset
        }
    }
    pub fn selected(value: &str) -> Self {
        Self {
            value: value.to_owned(),
            editing: true,
            cursor: value.len(),
            ..Default::default()
        }
    }
    pub fn move_to_end(&mut self) {
        self.cursor = self.value.len();
        self.anchor = self.cursor;
    }
    pub fn blur(&mut self) {
        self.editing = false;
        self.dragging = false;
        self.composition = None;
        self.move_to_end();
    }
    pub fn composing(&self) -> bool {
        self.composition.is_some()
    }
    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    fn units(&self, i: usize) -> usize {
        self.value[..i].encode_utf16().count()
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        byte(&self.value, r.start)..byte(&self.value, r.end.max(r.start))
    }
    fn utf16(&self, r: Range<usize>) -> Range<usize> {
        self.units(r.start)..self.units(r.end)
    }

    fn edit(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        mark: bool,
        selection: Option<Range<usize>>,
    ) {
        let span = range
            .map(|r| self.bytes(r))
            .or(self.composition.take())
            .unwrap_or_else(|| self.selection());
        // Leave room above the 250-character book limit for an editable error
        // state and IME preedit. Do not split a Unicode scalar when pasting.
        #[cfg(feature = "online")]
        let limit = if self.login == Some(sync::Field::Invitation) {
            16384usize
        } else {
            4096
        };
        #[cfg(not(feature = "online"))]
        let limit = 4096usize;
        let available = limit.saturating_sub(self.value.len() - span.len());
        let mut insert = String::new();
        for c in text
            .chars()
            .filter(|c| !c.is_control() || (self.multiline && *c == '\n'))
        {
            if insert.len() + c.len_utf8() > available {
                break;
            }
            insert.push(c);
        }
        let first = span.start;
        self.value.replace_range(span, &insert);
        let end = first + insert.len();
        self.composition = (mark && end != first).then_some(first..end);
        if let Some(sel) = selection {
            self.anchor = first + byte(&insert, sel.start);
            self.cursor = first + byte(&insert, sel.end);
        } else {
            self.anchor = end;
            self.cursor = end;
        }
    }
    fn prev(&self) -> usize {
        self.value[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(ix, _)| ix)
    }
    fn next(&self) -> usize {
        self.cursor
            + self.value[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(0, str::len)
    }
    pub fn at(&self, x: Pixels) -> usize {
        let layout = self.geometry.borrow();
        let Some(g) = layout.as_ref() else {
            return self.value.len();
        };
        if self.secret {
            let pos = g.line.closest_index_for_x(x - g.origin.x) / '•'.len_utf8();
            return self
                .value
                .char_indices()
                .nth(pos)
                .map_or(self.value.len(), |(ix, _)| ix);
        }
        if g.line.text.as_ref() != self.value {
            return self.value.len();
        }
        g.line.closest_index_for_x(x - g.origin.x)
    }
    pub fn select_at(&mut self, x: Pixels, extend: bool) {
        self.cursor = self.at(x);
        if !extend {
            self.anchor = self.cursor;
        }
    }
    fn note_index(&self, p: Point<Pixels>) -> usize {
        let lines = self.lines.borrow();
        let Some((start, g)) = lines
            .iter()
            .find(|(_, g)| g.bounds.bottom() > p.y)
            .or_else(|| lines.last())
        else {
            return 0;
        };
        let i = start + g.line.closest_index_for_x(p.x - g.origin.x);
        self.value.floor_char_boundary(i.min(self.value.len()))
    }

    pub fn note_select(&mut self, p: Point<Pixels>, extend: bool) {
        self.cursor = self.note_index(p);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.value.len();
    }
    pub fn key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        focus: &FocusHandle,
        cx: &mut Context<Reader>,
    ) -> bool {
        if self.composing() {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let cmd = modifiers.platform || modifiers.control;
        let sel = self.selection();
        match key {
            "enter" if self.multiline => self.edit(None, "\n", false, None),
            "up" | "down" if self.multiline => {
                let new_point = self
                    .lines
                    .borrow()
                    .iter()
                    .rev()
                    .find(|(i, _)| *i <= self.cursor)
                    .map(|(i, g)| {
                        point(
                            g.origin.x + g.line.x_for_index(self.cursor - i),
                            g.bounds.center().y
                                + g.bounds.size.height * if key == "up" { -1. } else { 1. },
                        )
                    });
                if let Some(p) = new_point {
                    self.note_select(p, modifiers.shift);
                }
            }
            "a" if cmd => self.select_all(),
            "v" if cmd => {
                if let Some(s) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.edit(None, &s, false, None);
                }
            }
            "c" | "x" if cmd => {
                if !self.secret && !sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.value[sel].to_owned()));
                    if key == "x" {
                        self.edit(None, "", false, None);
                    }
                }
            }
            "backspace" | "delete" => {
                if sel.is_empty() {
                    self.anchor = if key == "backspace" {
                        self.prev()
                    } else {
                        self.next()
                    };
                }
                self.edit(None, "", false, None);
            }
            "left" | "right" | "home" | "end" => {
                self.cursor = match key {
                    "home" => 0,
                    "end" => self.value.len(),
                    "left" if cmd => 0,
                    "right" if cmd => self.value.len(),
                    "left" if !modifiers.shift && !sel.is_empty() => sel.start,
                    "right" if !modifiers.shift && !sel.is_empty() => sel.end,
                    "left" => self.prev(),
                    _ => self.next(),
                };
                if !modifiers.shift {
                    self.anchor = self.cursor;
                }
            }
            _ => return false,
        }
        w.notify_text_input_changed(focus);
        cx.notify();
        true
    }
}

impl Reader {
    fn field(&self) -> &Search {
        #[cfg(feature = "online")]
        if self.sync.shown {
            return self.sync.field(self.sync.entry);
        }
        if self.editing_note() {
            &self.tools.draft
        } else if self.editing_query() {
            &self.tools.query
        } else if self.renaming() {
            &self.name
        } else {
            &self.search
        }
    }
    pub(super) fn field_mut(&mut self) -> &mut Search {
        #[cfg(feature = "online")]
        if self.sync.shown {
            return self.sync.input();
        }
        if self.editing_note() {
            &mut self.tools.draft
        } else if self.editing_query() {
            &mut self.tools.query
        } else if self.renaming() {
            &mut self.name
        } else {
            &mut self.search
        }
    }
    fn input(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        marked: bool,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.field().editing {
            return;
        }
        self.field_mut().edit(range, text, marked, selection);
        if self.editing_query() && !marked {
            self.find_in_book(cx);
        } else if self.reading.is_none() && !self.renaming() && !self.account_open() {
            self.shelf_page = 0;
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
}

impl EntityInputHandler for Reader {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let field = self.field();
        let span = field.bytes(range);
        *actual = Some(field.utf16(span.clone()));
        if field.secret {
            Some("•".repeat(field.value[span].encode_utf16().count()))
        } else {
            Some(field.value[span].to_owned())
        }
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let field = self.field();
        Some(UTF16Selection {
            range: field.utf16(field.selection()),
            reversed: field.cursor < field.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.field()
            .composition
            .clone()
            .map(|r| self.field().utf16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.field_mut().composition = None;
        if self.editing_query() {
            self.find_in_book(cx);
        }
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input(r, s, false, None, w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input(r, s, true, selected, w, cx);
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let field = self.field();
        if field.multiline {
            let bytes = field.bytes(range);
            let lines = field.lines.borrow();
            let (start, g) = lines.iter().rev().find(|(i, _)| *i <= bytes.start)?;
            let x = g.origin.x + g.line.x_for_index(bytes.start - start);
            return Some(Bounds::new(
                point(x, g.bounds.top()),
                size(px(1.), g.bounds.size.height),
            ));
        }
        let geometry = field.geometry.borrow();
        let Some(g) = geometry.as_ref() else {
            return Some(bounds);
        };
        if !field.secret && g.line.text.as_ref() != field.value {
            return Some(bounds);
        }
        let r = field.bytes(range);
        let x = |n| {
            (g.origin.x + g.line.x_for_index(field.displayed_byte(n)))
                .clamp(g.bounds.left(), g.bounds.right())
        };
        Some(Bounds::from_corners(
            point(x(r.start), g.bounds.top()),
            point(x(r.end), g.bounds.bottom()),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let f = self.field();
        Some(f.units(if f.multiline {
            f.note_index(p)
        } else {
            f.at(p.x)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::Search;
    #[test]
    fn password_painting_and_selection_use_masked_offsets() {
        let mut f = Search::selected("A密📖");
        f.secret = true;
        assert_eq!(f.display(), "•••");
        assert_eq!(f.displayed_byte("A密".len()), "••".len());
        assert_eq!(f.displayed_byte(f.cursor), f.display().len());
    }
    #[test]
    fn ime_and_emoji_replacement() {
        let mut field = Search::selected("《书名》批注");
        field.edit(None, "shu", true, Some(3..3));
        field.edit(None, "书🌛名", false, None);
        assert_eq!(field.value, "书🌛名");
        field.edit(Some(1..3), "", false, None);
        assert_eq!(field.value, "书名");
        field.edit(None, "籍", false, None);
        assert_eq!(field.value, "书籍名");
        field.select_all();
        field.edit(None, "秋天\n🌸", false, None);
        assert_eq!(field.value, "秋天🌸");
        assert_eq!(field.utf16(field.selection()), 4..4);
    }
}
