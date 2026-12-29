use super::*;

// 24 px grid, matching rounded terminals on navigation, toolbar and reader controls.
pub(super) fn glyph(key: &str, sz: f32, color: u32) -> Svg {
    let path = match key {
        "shelf" => "M4 4v16M8 4v16M12 7v13M15 4l5 15M3 7h6M3 17h6",
        "book" => "M12 6C9 4 5 4 2 5v14c3-1 7-1 10 1 3-2 7-2 10-1V5c-3-1-7-1-10 1Zm0 0v14",
        "comic" => {
            "M4 3h16a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM3 10h18M13 10v11M8 3l3 7"
        }
        "bookmark" => "M7 3h10a1 1 0 0 1 1 1v17l-6-4-6 4V4a1 1 0 0 1 1-1Z",
        "marked" => "M7 3h10a1 1 0 0 1 1 1v17l-6-4-6 4V4a1 1 0 0 1 1-1ZM9 10l2 2 4-4",
        "panel" => "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm4 0v16",
        "moon" => "M20.6 14A9 9 0 0 1 10 3.4 9 9 0 1 0 20.6 14Z",
        "sun" => {
            "M7 12a5 5 0 1 0 10 0 5 5 0 1 0-10 0ZM12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"
        }
        "update" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 7v10M8 13l4 4 4-4",
        "external" => "M6 18 18 6M7 6h11v11",
        "sync" => "M3 10a9 9 0 0 1 15-5l2 2M20 2v5h-5M21 14a9 9 0 0 1-15 5l-2-2M4 22v-5h5",
        "cloud" => "M7 18a5 5 0 1 1 0-10 6 6 0 0 1 11.3 2.3A4 4 0 0 1 18 18H7Z",
        "search" => "M17 10.5a6.9 6.9 0 1 0-13.8 0 6.9 6.9 0 1 0 13.8 0ZM15.5 15.5 21 21",
        "grid" => "M4 4h6v6H4ZM14 4h6v6h-6ZM4 14h6v6H4ZM14 14h6v6h-6Z",
        "list" => "M8 5h12M8 12h12M8 19h12M3 5h1M3 12h1M3 19h1",
        "more" => {
            "M5 11a1 1 0 1 0 0 2 1 1 0 0 0 0-2M12 11a1 1 0 1 0 0 2 1 1 0 0 0 0-2M19 11a1 1 0 1 0 0 2 1 1 0 0 0 0-2"
        }
        "edit" => "m15 5 4 4M4 20l4.5-1L20 7.5a2.8 2.8 0 0 0-4-4L4.8 15Z",
        "trash" => "M3 6h18M9 6V3h6v3M6 6l1 14h10l1-14M10 10v6M14 10v6",
        "restore" => "M4 10a8 8 0 1 1 1.6 7M4 4v6h6M12 8v5l3 2",
        "copy" => "M9 8h10v13H9zM5 16H4V3h10v2",
        "add" => "M4 12h16M12 4v16",
        "close" => "M6 6l12 12M6 18 18 6",
        "left" => "M15 5l-7 7 7 7",
        "right" => "M9 5l7 7-7 7",
        "down" => "M5 9l7 7 7-7",
        "back" => "M4 12h16M4 12l7-7M4 12l7 7",
        "sort" => "M3 5h11M3 11h8M3 17h5M17 6v14l-3-3M17 20l3-3",
        "focus" => {
            "M9 4H5a1 1 0 0 0-1 1v4M15 4h4a1 1 0 0 1 1 1v4M20 15v4a1 1 0 0 1-1 1h-4M9 20H5a1 1 0 0 1-1-1v-4"
        }
        "lines" => "M9 5h12M9 12h12M9 19h12M4 4v16M2 6l2-2 2 2M2 18l2 2 2-2",
        "expand" => "M3 9V4h5M16 4h5v5M21 15v5h-5M8 20H3v-5M4 5l5 5M20 19l-5-5",
        "swap" => "M3 8h18l-4-4M21 16H3l4 4",
        "contents" => "M9 5h12M9 12h12M9 19h12M3 5h1M3 12h1M3 19h1",
        "prev-chapter" => "M5 5v14M19 5l-8 7 8 7",
        "next-chapter" => "M19 5v14M5 5l8 7-8 7",
        "underline" => "M6 4v7a6 6 0 0 0 12 0V4M4 21h16",
        "lookup" => "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM15.5 15.5 21 21M7 8h6M7 12h4",
        "translate" => {
            "M3 5h12M9 3v2M12 5a15 15 0 0 1-9 12M5 8c1 3 4 6 7 7M13 21l4-11 4 11M14.5 17h5"
        }
        "note" => {
            "M15 4H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5M10 10l8-8 4 4-8 8-5 1Z"
        }
        "share" => "M12 3v12M7 8l5-5 5 5M5 11H3v9h18v-9h-2",
        "minus" => "M5 12h14",
        "up" => "m6 15 6-6 6 6",
        "check" => "M4 12l5 5L20 6",
        _ => unreachable!("missing glyph: {key}"),
    };
    svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{path}" fill="none" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"/></svg>"#).as_bytes()).size(px(sz)).flex_none().text_color(rgb(color))
}
