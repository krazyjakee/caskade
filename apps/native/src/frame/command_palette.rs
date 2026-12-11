//! Command palette (`Ctrl+K` / `Cmd+K`) (#220): jump to games, views,
//! settings sections, and context-first actions for the currently open game.

use crate::data::use_library_search;
use crate::game_menu::{MenuDialog, Target, use_game_menus};
use crate::input::use_input;
use crate::router::{Route, SETTINGS_TABS, use_router};
use crate::ui::{Button, Dialog, Svg, TextField, icons};
use caskade_ui_i18n::t;
use dioxus_native::prelude::keyboard_types::{Key, NamedKey};
use dioxus_native::prelude::*;

#[derive(Clone)]
struct PaletteItem {
    id: String,
    group: String,
    label: String,
    hint: String,
    action: PaletteAction,
}

#[derive(Clone)]
enum PaletteAction {
    Navigate(String),
    OpenGame(String),
    ToggleConsole,
    GamePlay { game_id: String, title: String },
    GameEdit { game_id: String, title: String },
}

/// Wraps the app shell so `Ctrl+K` / `Cmd+K` opens the command palette from
/// any view, restoring focus cleanly when closed.
#[component]
pub fn CommandPaletteRoot(children: Element) -> Element {
    let open = use_signal(|| false);
    let input = use_input();

    use_hook(move || {
        input.on_search_key(move || {
            let mut flag = open;
            flag.set(!flag());
        });
    });

    rsx! {
        {children}
        if open() {
            CommandPaletteDialog {
                on_close: move |_| {
                    let mut flag = open;
                    flag.set(false);
                }
            }
        }
    }
}

#[component]
fn CommandPaletteDialog(on_close: EventHandler<()>) -> Element {
    let router = use_router();
    let menus = use_game_menus();
    let route = router.route();
    let mut query = use_signal(String::new);
    let mut active_idx = use_signal(|| 0usize);

    let search_q = use_memo(move || query().trim().to_owned());
    let game_results = use_library_search(search_q.into());

    let current_game_id = match &route {
        Route::Game { id, .. } => Some(id.clone()),
        _ => None,
    };
    let current_game = {
        let id = current_game_id.clone().unwrap_or_default();
        crate::data::use_game(id)
    };
    let current_game_title = current_game_id.as_ref().and_then(|_| {
        current_game
            .read()
            .as_ref()
            .and_then(|res| res.as_ref().ok())
            .and_then(|g| g.as_ref())
            .map(|d| d.game.title.clone())
    });

    let q_lower = query().trim().to_ascii_lowercase();
    let matches_q = |label: &str, hint: &str| {
        q_lower.is_empty()
            || label.to_ascii_lowercase().contains(&q_lower)
            || hint.to_ascii_lowercase().contains(&q_lower)
    };

    let mut items: Vec<PaletteItem> = Vec::new();

    // 1. Context-first actions for the currently open game page.
    if let (Some(game_id), Some(title)) = (current_game_id.clone(), current_game_title) {
        let play_item = PaletteItem {
            id: format!("ctx-play-{game_id}"),
            group: t!("Current game"),
            label: t!("Play {title}", title = title.clone()),
            hint: t!("Start this game"),
            action: PaletteAction::GamePlay {
                game_id: game_id.clone(),
                title: title.clone(),
            },
        };
        if matches_q(&play_item.label, &play_item.hint) {
            items.push(play_item);
        }
        let edit_item = PaletteItem {
            id: format!("ctx-edit-{game_id}"),
            group: t!("Current game"),
            label: t!("Edit {title}…", title = title.clone()),
            hint: t!("Open game details editor"),
            action: PaletteAction::GameEdit { game_id, title },
        };
        if matches_q(&edit_item.label, &edit_item.hint) {
            items.push(edit_item);
        }
    }

    // 2. Matching library games when the user typed something.
    if !q_lower.is_empty()
        && let Some(Ok(page)) = game_results.read().as_ref()
    {
        for game in page.items.iter().take(6) {
            items.push(PaletteItem {
                id: format!("game-{}", game.id),
                group: t!("Games"),
                label: game.title.clone(),
                hint: game.platforms.join(" · "),
                action: PaletteAction::OpenGame(game.id.clone()),
            });
        }
    }

    // 3. Top-level views & actions.
    let views: Vec<(&str, String, String, PaletteAction)> = vec![
        (
            "view-home",
            t!("Home"),
            t!("View"),
            PaletteAction::Navigate("/".into()),
        ),
        (
            "view-library",
            t!("Library"),
            t!("View"),
            PaletteAction::Navigate("/library".into()),
        ),
        (
            "view-collections",
            t!("Collections"),
            t!("View"),
            PaletteAction::Navigate("/collections".into()),
        ),
        (
            "view-store",
            t!("Store"),
            t!("View"),
            PaletteAction::Navigate("/store".into()),
        ),
        (
            "view-activity",
            t!("Activity"),
            t!("View"),
            PaletteAction::Navigate("/activity".into()),
        ),
        (
            "action-console",
            if crate::console::is_console() {
                t!("Switch to desktop mode")
            } else {
                t!("Switch to console mode")
            },
            t!("Action"),
            PaletteAction::ToggleConsole,
        ),
    ];
    for (id, label, hint, action) in views {
        if matches_q(&label, &hint) {
            items.push(PaletteItem {
                id: id.into(),
                group: t!("Navigate"),
                label,
                hint,
                action,
            });
        }
    }

    // 4. Settings tabs.
    for tab in SETTINGS_TABS {
        let label = t!("Settings → {tab}", tab = tab);
        if matches_q(&label, "settings") {
            items.push(PaletteItem {
                id: format!("settings-{tab}"),
                group: t!("Settings"),
                label,
                hint: t!("Settings"),
                action: PaletteAction::Navigate(format!("/settings/{tab}")),
            });
        }
    }

    items.truncate(18);
    if active_idx() >= items.len() && !items.is_empty() {
        active_idx.set(0);
    }

    let run_action = move |action: PaletteAction| {
        on_close.call(());
        match action {
            PaletteAction::Navigate(href) => router.navigate(&href),
            PaletteAction::OpenGame(id) => router.open_game(&id),
            PaletteAction::ToggleConsole => crate::console::toggle(),
            PaletteAction::GamePlay { game_id, title } => {
                if let Some(menus) = menus {
                    menus.play(Target {
                        game_id,
                        title,
                        entry_id: None,
                    });
                }
            }
            PaletteAction::GameEdit { game_id, title } => {
                if let Some(menus) = menus {
                    menus.dialog(
                        Target {
                            game_id,
                            title,
                            entry_id: None,
                        },
                        MenuDialog::Edit,
                    );
                }
            }
        }
    };

    let items_for_key = items.clone();
    let on_keydown = move |event: KeyboardEvent| match event.key() {
        Key::Named(NamedKey::ArrowDown) => {
            event.prevent_default();
            if !items_for_key.is_empty() {
                active_idx.set((active_idx() + 1) % items_for_key.len());
            }
        }
        Key::Named(NamedKey::ArrowUp) => {
            event.prevent_default();
            if !items_for_key.is_empty() {
                active_idx.set((active_idx() + items_for_key.len() - 1) % items_for_key.len());
            }
        }
        Key::Named(NamedKey::Enter) => {
            event.prevent_default();
            if let Some(item) = items_for_key.get(active_idx()) {
                run_action(item.action.clone());
            }
        }
        _ => {}
    };

    rsx! {
        Dialog {
            title: t!("Command palette"),
            on_close: move |_| on_close.call(()),
            class: "max-w-xl",
            div {
                "data-cs": "command-palette",
                class: "flex w-full flex-col gap-3",
                onkeydown: on_keydown,
                div { "data-part": "input",
                    TextField {
                        label: Some(t!("Search games, views, settings, or actions")),
                        value: query(),
                        placeholder: Some(t!("Type a game, setting, or command…")),
                        on_input: move |value: String| {
                            query.set(value);
                            active_idx.set(0);
                        },
                    }
                }
                div {
                    "data-part": "list",
                    role: "listbox",
                    class: "flex max-h-80 flex-col gap-1 overflow-y-auto",
                    if items.is_empty() {
                        p {
                            "data-part": "empty",
                            class: "py-6 text-center text-sm text-fg-subtle",
                            {t!("No matching commands or games.")}
                        }
                    } else {
                        for (idx, item) in items.iter().enumerate() {
                            {
                                let action = item.action.clone();
                                let selected = idx == active_idx();
                                rsx! {
                                    Button {
                                        key: "{item.id}",
                                        "data-part": "item",
                                        "data-selected": if selected { "true" } else { "false" },
                                        "data-spatial": "focusable",
                                        class: "flex w-full items-center justify-between gap-3 rounded-control border border-transparent px-3 py-2 text-left text-sm text-fg data-selected:border-accent-alt data-selected:bg-surface-hover",
                                        on_press: move |_| run_action(action.clone()),
                                        span { class: "flex min-w-0 items-center gap-2",
                                            Svg { icon: icons::SEARCH, class: "size-4 shrink-0 text-fg-muted" }
                                            span { class: "truncate font-medium", "{item.label}" }
                                        }
                                        span { class: "shrink-0 text-xs text-fg-subtle",
                                            "{item.group} · {item.hint}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
