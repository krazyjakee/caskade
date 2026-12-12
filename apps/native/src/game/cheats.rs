//! Libretro `.cht` cheats panel on the game page (#216), with honest notice
//! that active cheats automatically switch RetroAchievements from hardcore to
//! softcore for that session.

use crate::ui::{Button, Switch, icons};
use caskade_core::emulation::GameCheats;
use caskade_ui_i18n::t;
use dioxus_native::prelude::*;

#[component]
pub fn CheatsPanel(game_id: String) -> Element {
    let data = super::data::use_page_data();
    let loaded = {
        let (data, game_id) = (data.clone(), game_id.clone());
        super::data::use_answer(caskade_ui_data::Key::Game(game_id.clone()), move || {
            (data.cheats)(game_id.clone())
        })
    };
    let current: Option<GameCheats> = loaded
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok().cloned())
        .flatten();
    let mut error = use_signal(|| None::<String>);

    let on_import = {
        let (data, game_id) = (data.clone(), game_id.clone());
        move |_| {
            let (data, game_id) = (data.clone(), game_id.clone());
            error.set(None);
            spawn(async move {
                let title = t!("Choose a Libretro cheat file");
                let picked = caskade_app::runtime::spawn_blocking(move || {
                    crate::dialogs::pick_file(&title, Some(("Libretro cheats", &["cht"])))
                })
                .await
                .ok()
                .flatten();
                let Some(path) = picked else {
                    return;
                };
                if let Err(err) = (data.import_cheats)(game_id, path).await {
                    error.set(Some(err.summary));
                }
            });
        }
    };

    let on_clear = {
        let (data, game_id) = (data.clone(), game_id.clone());
        move |_| {
            let (data, game_id) = (data.clone(), game_id.clone());
            spawn(async move {
                let _ = (data.set_cheats)(game_id, GameCheats::default()).await;
            });
        }
    };

    let has_enabled = current.as_ref().is_some_and(GameCheats::has_enabled);

    rsx! {
        section {
            "data-cs": "game-cheats",
            class: "mt-8",
            "aria-labelledby": "game-cheats-heading",
            div { class: "flex flex-wrap items-center justify-between gap-3",
                h2 { id: "game-cheats-heading", class: "font-display text-xl font-semibold",
                    {t!("Cheats")}
                }
                div { class: "flex items-center gap-2",
                    Button {
                        "data-part": "import",
                        "data-spatial": "focusable",
                        icon: Some(icons::FILE_PLUS_CORNER),
                        on_press: on_import,
                        {t!("From file…")}
                    }
                    if current.is_some() {
                        Button {
                            "data-part": "clear",
                            "data-spatial": "focusable",
                            on_press: on_clear,
                            {t!("Remove")}
                        }
                    }
                }
            }
            if let Some(msg) = error() {
                p { role: "alert", class: "mt-2 text-sm text-danger", "{msg}" }
            }
            if has_enabled {
                p {
                    "data-part": "softcore-notice",
                    class: "mt-3 rounded-control border border-warning bg-surface-raised px-3 py-2 text-xs text-warning",
                    {t!("Cheats are enabled for RetroArch. RetroAchievements hardcore mode will automatically switch to softcore for this session.")}
                }
            }
            if let Some(set) = current {
                div {
                    "data-part": "list",
                    class: "mt-3 flex flex-col gap-2 rounded-panel border border-border bg-surface-raised p-4",
                    if let Some(name) = &set.source_name {
                        p { class: "font-mono text-xs text-fg-subtle", "{name}" }
                    }
                    for (idx, cheat) in set.cheats.iter().enumerate() {
                        {
                            let mut next_set = set.clone();
                            let (data, game_id) = (data.clone(), game_id.clone());
                            rsx! {
                                div {
                                    key: "cht-{cheat.index}-{idx}",
                                    "data-part": "item",
                                    class: "flex items-center justify-between gap-3 border-t border-border pt-2 first:border-t-0 first:pt-0",
                                    div { class: "min-w-0",
                                        p { class: "truncate text-sm text-fg", "{cheat.description}" }
                                        if !cheat.code.is_empty() {
                                            p { class: "truncate font-mono text-xs text-fg-subtle", "{cheat.code}" }
                                        }
                                    }
                                    Switch {
                                        "aria-label": cheat.description.clone(),
                                        checked: cheat.enabled,
                                        on_change: move |on: bool| {
                                            if let Some(entry) = next_set.cheats.get_mut(idx) {
                                                entry.enabled = on;
                                            }
                                            let (data, game_id, payload) = (data.clone(), game_id.clone(), next_set.clone());
                                            spawn(async move {
                                                let _ = (data.set_cheats)(game_id, payload).await;
                                            });
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                p {
                    "data-part": "empty",
                    class: "mt-2 text-sm text-fg-subtle",
                    {t!("Load a Libretro .cht file to toggle cheats before launching in RetroArch.")}
                }
            }
        }
    }
}
