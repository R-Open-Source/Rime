use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct Search {
    pub value: String,
    pub editing: bool,
    pub selected: bool,
    composition: Option<Range<usize>>,
}
impl Search {
    fn end(&self) -> usize {
        self.value.encode_utf16().count()
    }
    fn selection(&self) -> Range<usize> {
        let end = self.end();
        if self.selected { 0..end } else { end..end }
    }
    fn edit(&mut self, range: Option<Range<usize>>, text: &str, mark: bool) {
        let range = range
            .or(self.composition.take())
            .unwrap_or_else(|| self.selection());
        let mut units: Vec<u16> = self.value.encode_utf16().collect();
        let a = range.start.min(units.len());
        let b = range.end.clamp(a, units.len());
        let add: Vec<_> = text
            .chars()
            .filter(|c| !c.is_control())
            .take(160)
            .collect::<String>()
            .encode_utf16()
            .collect();
        let end = a + add.len();
        units.splice(a..b, add);
        self.value = String::from_utf16_lossy(&units).chars().take(160).collect();
        self.selected = false;
        self.composition = mark.then_some(a..end);
    }
    pub fn key(&mut self, key: &str, cmd: bool, cx: &mut Context<Reader>) {
        if self.composition.is_some() {
            return;
        }
        match key {
            "escape" => *self = Self::default(),
            "enter" => {
                self.editing = false;
                self.selected = false;
            }
            "backspace" | "delete" if self.selected => self.edit(None, "", false),
            "backspace" => {
                if let Some((start, _)) = self.value.grapheme_indices(true).next_back() {
                    self.value.truncate(start);
                }
            }
            "a" if cmd => self.selected = true,
            "v" if cmd => {
                if let Some(s) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.edit(None, &s, false)
                }
            }
            "c" if cmd && self.selected => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()))
            }
            _ => return,
        }
        cx.notify();
    }
}
impl EntityInputHandler for Reader {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let v: Vec<u16> = self.search.value.encode_utf16().collect();
        Some(String::from_utf16_lossy(v.get(r)?))
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.search.selection(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.search.composition.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.search.composition = None;
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.edit(range, text, false);
        self.shelf_page = 0;
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.edit(r, s, true);
        self.shelf_page = 0;
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.search.end())
    }
}
