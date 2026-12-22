//! Bookshelf actions. Keep a content ID, never the index of a sorted or filtered tile.
use super::*;

pub(super) enum Panel {
    Menu { at: Point<Pixels>, cursor: usize },
    Rename,
    Remove,
}
pub(super) struct Popup {
    pub book: Book,
    pub panel: Panel,
}

#[derive(Clone)]
pub(super) enum Choice {
    Rename,
    Copy,
    Remove,
    Suggest,
    Clear,
    Confirm,
    Restore(String),
    Cancel,
}

pub(super) fn suggestion(name: &str) -> Option<String> {
    let (_, rest) = name.split_once('《')?;
    let (short, _) = rest.split_once('》')?;
    let title = short.trim();
    (!title.is_empty() && title != name).then(|| title.to_owned())
}

impl Reader {
    pub(super) fn show_menu(
        &mut self,
        book: &str,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.reading.is_some() {
            return;
        }
        let Some(book) = self
            .books
            .iter()
            .find(|b| b.id == book && !b.trashed)
            .cloned()
        else {
            return;
        };
        self.notice.clear();
        self.undo = None;
        self.search.blur();
        self.popup = Some(Popup {
            book,
            panel: Panel::Menu { at, cursor: 0 },
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }
    pub(super) fn renaming(&self) -> bool {
        matches!(self.popup.as_ref().map(|p| &p.panel), Some(Panel::Rename))
    }
    pub(super) fn rename_valid(&self) -> bool {
        !self.name.composing() && rread_core::valid_title(self.name.value.trim())
    }

    pub(super) fn choose_action(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Choice::Restore(id) = choice {
            self.popup = None;
            self.change_book(id, None, false, cx);
            return;
        }
        let Some(popup) = &mut self.popup else { return };
        match choice {
            Choice::Rename => {
                self.name = search::Search::selected(&popup.book.title);
                popup.panel = Panel::Rename;
                w.focus(&self.focus, cx);
            }
            Choice::Suggest => {
                if let Some(t) = suggestion(&popup.book.title) {
                    self.name = search::Search::selected(&t);
                    self.name.move_to_end();
                }
            }
            Choice::Clear => self.name = search::Search::selected(""),
            Choice::Copy => {
                cx.write_to_clipboard(ClipboardItem::new_string(popup.book.title.clone()));
                self.notice = "已复制书名".into();
                self.popup = None;
            }
            Choice::Remove => popup.panel = Panel::Remove,
            Choice::Cancel => self.popup = None,
            Choice::Confirm => {
                let id = popup.book.id.clone();
                let remove = matches!(popup.panel, Panel::Remove);
                if !remove && !self.rename_valid() {
                    return;
                }
                let value = (!remove).then(|| self.name.value.trim().to_owned());
                self.popup = None;
                self.change_book(id, value, remove, cx);
            }
            Choice::Restore(_) => unreachable!(),
        }
        if self.popup.is_none() {
            self.name = Default::default();
        }
        cx.notify();
    }

    fn change_book(
        &mut self,
        id: String,
        name: Option<String>,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.books.iter().find(|b| b.id == id) else {
            return;
        };
        if name.as_ref() == Some(&book.title) {
            cx.notify();
            return;
        }
        let rename = name.is_some();
        let root = self.root.clone();
        let action_id = id.clone();
        self.undo = None;
        self.job(
            cx,
            move || {
                let lib = Library::open(root)?;
                if let Some(title) = name {
                    lib.rename_book(&action_id, &title)?;
                } else {
                    lib.set_trashed(&action_id, remove)?;
                }
                lib.inventory()
            },
            move |s, books| {
                s.books = books;
                if rename {
                    if let Some(b) = s.books.iter().find(|b| b.id == id)
                        && !b
                            .title
                            .to_lowercase()
                            .contains(&s.search.value.trim().to_lowercase())
                    {
                        s.search = Default::default();
                    }
                    s.notice = "书名已更新".into();
                } else if remove {
                    s.notice = "已移至最近删除".into();
                    s.undo = Some(id);
                } else {
                    let remote = s.books.iter().any(|b| b.id == id && b.cloud_only);
                    s.notice = if remote {
                        "已请求恢复，连接原同步服务器后下载"
                    } else {
                        "已恢复到书架"
                    }
                    .into();
                    if !remote && s.filter == 4 && !s.books.iter().any(|b| b.trashed) {
                        s.filter = 0;
                        s.search = Default::default();
                        s.shelf_page = 0;
                    }
                }
            },
        );
    }

    pub(super) fn panel_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let Some(popup) = self.popup.as_mut() else {
            return;
        };
        if self.name.composing() {
            return;
        }
        let mut act = None;
        if key == "escape" {
            act = Some(Choice::Cancel);
        } else {
            match &mut popup.panel {
                Panel::Menu { cursor, .. } => {
                    match key {
                        "up" => *cursor = (*cursor + 2) % 3,
                        "down" | "tab" => *cursor = (*cursor + 1) % 3,
                        "enter" | "space" => {
                            act = Some(
                                [Choice::Rename, Choice::Copy, Choice::Remove][*cursor].clone(),
                            )
                        }
                        "f2" => act = Some(Choice::Rename),
                        "delete" | "backspace" => act = Some(Choice::Remove),
                        _ => return,
                    }
                    cx.notify();
                }
                Panel::Rename => {
                    if key == "enter" {
                        act = Some(Choice::Confirm);
                    } else if !self.name.key(event, w, &self.focus, cx) {
                        return;
                    }
                }
                Panel::Remove => {
                    // Destructive choices require a fresh, intentional confirmation.
                    if key == "enter" && !event.is_held {
                        act = Some(Choice::Confirm);
                    }
                }
            }
        }
        if let Some(choice) = act {
            self.choose_action(choice, w, cx);
        }
        cx.stop_propagation();
    }
}
