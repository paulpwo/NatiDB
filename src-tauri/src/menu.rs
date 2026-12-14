//! Native application menu. Custom items emit one Tauri event, `menu`, whose payload is the item id; the
//! frontend dispatcher (`src/lib/menu/menuEvents.ts`) maps ids to actions. Predefined items (Undo, Copy, Quit, ...)
//! are handled by the OS and never reach the frontend.

use tauri::menu::{
    AboutMetadataBuilder, Menu, MenuBuilder, MenuItem, PredefinedMenuItem, SubmenuBuilder,
    WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Emitter, Runtime};

/// Name of the event every custom item emits.
pub const MENU_EVENT: &str = "menu";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    Mac,
    Other,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else {
            Platform::Other
        }
    }
}

/// One custom menu item. `only` restricts it to a platform (`None` means every platform).
pub struct ItemSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub accelerator: Option<&'static str>,
    pub only: Option<Platform>,
}

const fn spec(
    id: &'static str,
    label: &'static str,
    accelerator: Option<&'static str>,
    only: Option<Platform>,
) -> ItemSpec {
    ItemSpec {
        id,
        label,
        accelerator,
        only,
    }
}

/// Every custom item of the menu. The ids are the contract with the frontend (see docs/ARCHITECTURE.md).
pub const ITEMS: &[ItemSpec] = &[
    spec("check-updates", "Check for Updates\u{2026}", None, None),
    spec("settings", "Settings\u{2026}", Some("CmdOrCtrl+,"), None),
    spec(
        "new-connection",
        "New Connection\u{2026}",
        Some("CmdOrCtrl+Shift+N"),
        None,
    ),
    spec("new-script", "New Script", Some("CmdOrCtrl+T"), None),
    spec(
        "open-script",
        "Open Script\u{2026}",
        Some("CmdOrCtrl+O"),
        None,
    ),
    spec("save", "Save", Some("CmdOrCtrl+S"), None),
    spec("close-tab", "Close Tab", Some("CmdOrCtrl+W"), None),
    spec(
        "command-palette",
        "Command Palette",
        Some("CmdOrCtrl+K"),
        None,
    ),
    spec(
        "toggle-sidebar",
        "Toggle Sidebar",
        Some("CmdOrCtrl+B"),
        None,
    ),
    spec(
        "query-history",
        "Query History",
        Some("CmdOrCtrl+Shift+H"),
        None,
    ),
    spec(
        "run-statement",
        "Run Statement",
        Some("CmdOrCtrl+Enter"),
        None,
    ),
    spec(
        "run-script",
        "Run Script",
        Some("CmdOrCtrl+Shift+Enter"),
        None,
    ),
    spec("ask-ai", "Ask AI\u{2026}", Some("CmdOrCtrl+I"), None),
    spec("zoom-in", "Zoom In", Some("CmdOrCtrl+="), None),
    spec("zoom-out", "Zoom Out", Some("CmdOrCtrl+-"), None),
    spec("zoom-reset", "Actual Size", Some("CmdOrCtrl+0"), None),
    spec("help-github", "NatiDB on GitHub", None, None),
    spec("help-issue", "Report an Issue", None, None),
];

/// Ids of the custom items present on `platform`, in declaration order.
pub fn custom_ids(platform: Platform) -> Vec<&'static str> {
    ITEMS
        .iter()
        .filter(|s| s.only.is_none_or(|p| p == platform))
        .map(|s| s.id)
        .collect()
}

pub fn is_custom_id(id: &str) -> bool {
    ITEMS.iter().any(|s| s.id == id)
}

fn item<R: Runtime>(app: &AppHandle<R>, id: &str) -> tauri::Result<MenuItem<R>> {
    let s = ITEMS
        .iter()
        .find(|s| s.id == id)
        .expect("menu item id is declared in ITEMS");
    debug_assert!(
        custom_ids(Platform::current()).contains(&id),
        "{id} is not available on this platform"
    );
    let mut b = tauri::menu::MenuItemBuilder::with_id(s.id, s.label);
    if let Some(a) = s.accelerator {
        b = b.accelerator(a);
    }
    b.build(app)
}

/// Shown in the About panel (copyright and credits) and in Settings > About.
pub const DEVELOPER: &str = "Paul Osinga";

/// Builds the whole menu for the current platform.
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let mac = Platform::current() == Platform::Mac;
    let name = app.package_info().name.clone();
    let about = AboutMetadataBuilder::new()
        .name(Some(name.clone()))
        .version(Some(app.package_info().version.to_string()))
        .website(Some("https://github.com/paulpwo/NatiDB"))
        .license(Some("MIT"))
        .authors(Some(vec![DEVELOPER.to_string()]))
        .copyright(Some(format!("© 2026 {DEVELOPER}")))
        .credits(Some(format!("Developed by {DEVELOPER}")))
        .comments(Some(format!("Developed by {DEVELOPER}")))
        .build();

    let mut menu = MenuBuilder::new(app);

    if mac {
        let app_menu = SubmenuBuilder::new(app, &name)
            .item(&PredefinedMenuItem::about(
                app,
                Some(&format!("About {name}")),
                Some(about),
            )?)
            .separator()
            .item(&item(app, "check-updates")?)
            .item(&item(app, "settings")?)
            .separator()
            .services()
            .separator()
            .item(&PredefinedMenuItem::hide(
                app,
                Some(&format!("Hide {name}")),
            )?)
            .hide_others()
            .show_all()
            .separator()
            .item(&PredefinedMenuItem::quit(
                app,
                Some(&format!("Quit {name}")),
            )?)
            .build()?;
        menu = menu.item(&app_menu);
    }

    let mut file = SubmenuBuilder::new(app, "File")
        .item(&item(app, "new-connection")?)
        .item(&item(app, "new-script")?)
        .item(&item(app, "open-script")?)
        .separator()
        .item(&item(app, "save")?)
        .item(&item(app, "close-tab")?);
    if !mac {
        file = file
            .separator()
            .item(&item(app, "settings")?)
            .separator()
            .item(&PredefinedMenuItem::quit(app, Some("Exit"))?);
    }

    // Undo/Redo/Cut/Copy/Paste/Select All must exist for the shortcuts to work in the macOS webview.
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(&item(app, "ask-ai")?)
        .build()?;

    let view = SubmenuBuilder::new(app, "View")
        .item(&item(app, "command-palette")?)
        .item(&item(app, "toggle-sidebar")?)
        .item(&item(app, "query-history")?)
        .separator()
        .item(&item(app, "run-statement")?)
        .item(&item(app, "run-script")?)
        .separator()
        .item(&item(app, "zoom-in")?)
        .item(&item(app, "zoom-out")?)
        .item(&item(app, "zoom-reset")?)
        .separator()
        .fullscreen()
        .build()?;

    let mut window = SubmenuBuilder::with_id(app, WINDOW_SUBMENU_ID, "Window")
        .minimize()
        .maximize();
    if mac {
        window = window
            .separator()
            .item(&PredefinedMenuItem::bring_all_to_front(app, None)?);
    }

    let mut help = SubmenuBuilder::new(app, "Help");
    if !mac {
        help = help.item(&item(app, "check-updates")?).separator();
    }
    let help = help
        .item(&item(app, "help-github")?)
        .item(&item(app, "help-issue")?)
        .build()?;

    menu.item(&file.build()?)
        .item(&edit)
        .item(&view)
        .item(&window.build()?)
        .item(&help)
        .build()
}

/// Forwards a custom item to the frontend; predefined items are ignored.
pub fn on_event<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if is_custom_id(id) {
        let _ = app.emit(MENU_EVENT, id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn declares_the_expected_ids() {
        let expected = [
            "check-updates",
            "settings",
            "new-connection",
            "new-script",
            "open-script",
            "save",
            "close-tab",
            "command-palette",
            "toggle-sidebar",
            "query-history",
            "run-statement",
            "run-script",
            "ask-ai",
            "zoom-in",
            "zoom-out",
            "zoom-reset",
            "help-github",
            "help-issue",
        ];
        for platform in [Platform::Mac, Platform::Other] {
            let ids = custom_ids(platform);
            for id in expected {
                assert!(ids.contains(&id), "{id} missing on {platform:?}");
            }
        }
    }

    #[test]
    fn ids_and_accelerators_are_unique() {
        let ids: HashSet<_> = ITEMS.iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), ITEMS.len());
        let accels: Vec<_> = ITEMS.iter().filter_map(|s| s.accelerator).collect();
        let unique: HashSet<_> = accels.iter().collect();
        assert_eq!(unique.len(), accels.len());
    }

    #[test]
    fn settings_and_close_tab_shortcuts() {
        let get = |id| ITEMS.iter().find(|s| s.id == id).unwrap();
        assert_eq!(get("settings").accelerator, Some("CmdOrCtrl+,"));
        assert_eq!(get("close-tab").accelerator, Some("CmdOrCtrl+W"));
        assert_eq!(get("run-script").accelerator, Some("CmdOrCtrl+Shift+Enter"));
    }

    #[test]
    fn ask_ai_is_cmd_i_on_every_platform() {
        let get = |id| ITEMS.iter().find(|s| s.id == id).unwrap();
        assert_eq!(get("ask-ai").accelerator, Some("CmdOrCtrl+I"));
        assert!(get("ask-ai").only.is_none());
        assert!(is_custom_id("ask-ai"));
    }

    #[test]
    fn zoom_uses_cmd_plus_minus_zero_on_every_platform() {
        let get = |id| ITEMS.iter().find(|s| s.id == id).unwrap();
        assert_eq!(get("zoom-in").accelerator, Some("CmdOrCtrl+="));
        assert_eq!(get("zoom-out").accelerator, Some("CmdOrCtrl+-"));
        assert_eq!(get("zoom-reset").accelerator, Some("CmdOrCtrl+0"));
        for id in ["zoom-in", "zoom-out", "zoom-reset"] {
            assert!(get(id).only.is_none());
        }
    }

    #[test]
    fn about_panel_credits_the_developer() {
        assert_eq!(DEVELOPER, "Paul Osinga");
    }

    #[test]
    fn only_custom_ids_reach_the_frontend() {
        assert!(is_custom_id("settings"));
        assert!(!is_custom_id("quit"));
        assert!(!is_custom_id("copy"));
    }
}
