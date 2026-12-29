use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};

actions!(rime, [Updates, HideReader, HideOthers, ShowAll, QuitReader]);

#[cfg(rime_sparkle)]
fn updates(_: &Updates, _: &mut App) {
    unsafe extern "C" {
        fn rime_check_updates();
    }
    // SAFETY: GPUI delivers this menu action on AppKit's main thread. The
    // shim accepts no pointers and owns its Sparkle controller for its lifetime.
    unsafe { rime_check_updates() }
}

pub(super) fn install(cx: &mut App, reader: gpui::WeakEntity<super::Reader>) {
    #[cfg(rime_sparkle)]
    {
        cx.on_action(updates);
        unsafe extern "C" {
            fn rime_start_updates();
        }
        // SAFETY: install is called on the AppKit thread after window creation.
        unsafe { rime_start_updates() }
    }
    #[cfg(not(rime_sparkle))]
    {
        let window = reader.clone();
        cx.on_action(move |_: &Updates, cx| {
            window
                .update(cx, |s, cx| {
                    s.update_action(super::updates::Command::Open, cx)
                })
                .ok();
        });
    }
    cx.on_action(|_: &HideReader, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(move |_: &QuitReader, cx| {
        if !reader
            .upgrade()
            .is_some_and(|r| r.read(cx).updates.installing())
        {
            cx.quit();
        }
    });
    cx.bind_keys([
        KeyBinding::new("cmd-h", HideReader, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-q", QuitReader, None),
    ]);
    let update = "检查更新…";
    cx.set_menus([Menu::new("Rime").items([
        MenuItem::action(update, Updates),
        MenuItem::separator(),
        MenuItem::os_submenu("服务", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("隐藏 Rime", HideReader),
        MenuItem::action("隐藏其他", HideOthers),
        MenuItem::action("全部显示", ShowAll),
        MenuItem::separator(),
        MenuItem::action("退出 Rime", QuitReader),
    ])]);
}
