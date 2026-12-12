//! Library-wide random game picker ("What should I play?") (#223).

use crate::data::DataSource;
use crate::game_menu::{Target, use_game_menus};
use crate::router::use_router;
use crate::ui::{Button, ButtonVariant, Dialog, GameArt, Segment, SegmentedControl, icons};
use caskade_core::db::{RandomGameRequest, RandomGameScope};
use caskade_core::model::{GameFilter, GameSummary};
use caskade_ui_i18n::{format, t};
use dioxus_native::prelude::*;

fn scope_key(scope: RandomGameScope) -> &'static str {
    match scope {
        RandomGameScope::CurrentFilter => "current",
        RandomGameScope::Installed => "installed",
        RandomGameScope::NeverPlayed => "unplayed",
        RandomGameScope::Favourites => "favourites",
        RandomGameScope::All => "all",
    }
}

fn scope_from_key(key: &str) -> RandomGameScope {
    match key {
        "installed" => RandomGameScope::Installed,
        "unplayed" => RandomGameScope::NeverPlayed,
        "favourites" => RandomGameScope::Favourites,
        "all" => RandomGameScope::All,
        _ => RandomGameScope::CurrentFilter,
    }
}

/// Modal dialog picking a random visible game in the chosen scope with
/// one-press Play, Open page, and Pick again.
#[component]
pub fn RandomGameDialog(
    initial_scope: RandomGameScope,
    #[props(default)] filter: GameFilter,
    #[props(default)] local_only: bool,
    #[props(default)] platform: Option<String>,
    #[props(default)] query: Option<String>,
    on_close: EventHandler<()>,
) -> Element {
    let source = use_context::<DataSource>();
    let router = use_router();
    let menus = use_game_menus();

    let mut scope = use_signal(move || initial_scope);
    let mut picked = use_signal(|| None::<GameSummary>);
    let mut loading = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let roll = {
        let library = source.library.clone();
        let platform = platform.clone();
        let query = query.clone();
        move |next_scope: RandomGameScope, exclude: Option<String>| {
            let library = library.clone();
            let req = RandomGameRequest {
                scope: next_scope,
                filter,
                local_only,
                platform: platform.clone(),
                query: query.clone(),
                exclude_game_id: exclude,
            };
            loading.set(true);
            error.set(None);
            spawn(async move {
                let res = crate::data::change(async move { library.pick_random(&req).await }).await;
                match res {
                    Ok(game) => picked.set(game),
                    Err(err) => error.set(Some(err.summary)),
                }
                loading.set(false);
            });
        }
    };

    // Roll once on open.
    use_hook({
        let mut roll = roll.clone();
        move || roll(initial_scope, None)
    });

    let scope_options = vec![
        Segment::new("current", t!("This view")),
        Segment::new("installed", t!("Installed")),
        Segment::new("unplayed", t!("Never played")),
        Segment::new("favourites", t!("Favourites")),
        Segment::new("all", t!("All games")),
    ];

    let mut roll_scope = roll.clone();
    let mut roll_again = roll;

    rsx! {
        Dialog {
            title: t!("What should I play?"),
            on_close: move |_| on_close.call(()),
            class: "max-w-lg",
            div {
                "data-cs": "random-picker",
                class: "flex w-full flex-col gap-4",
                SegmentedControl {
                    "aria-label": t!("Pick from"),
                    value: scope_key(scope()).to_owned(),
                    options: scope_options,
                    on_change: move |value: String| {
                        let next = scope_from_key(&value);
                        scope.set(next);
                        roll_scope(next, None);
                    },
                }
                if let Some(msg) = error() {
                    p { role: "alert", class: "text-sm text-danger", "{msg}" }
                } else if loading() {
                    p { role: "status", class: "py-8 text-center text-sm text-fg-muted",
                        {t!("Picking a game…")}
                    }
                } else if let Some(game) = picked() {
                    div {
                        "data-part": "result",
                        class: "flex items-center gap-4 rounded-panel border border-border bg-surface-raised p-4",
                        div { class: "h-28 w-20 shrink-0 overflow-hidden rounded-control",
                            GameArt {
                                image: crate::library::art_url(game.cover.as_ref()),
                                class: "size-full".to_owned(),
                            }
                        }
                        div { class: "flex min-w-0 flex-1 flex-col gap-1",
                            h3 { class: "truncate font-display text-lg font-semibold text-fg",
                                "{game.title}"
                            }
                            if !game.platforms.is_empty() {
                                p { class: "text-xs text-fg-muted", "{game.platforms.join(\" · \")}" }
                            }
                            p { class: "text-xs text-fg-subtle",
                                if game.playtime_ms > 0 {
                                    {t!("Played {time}", time = format::duration(game.playtime_ms))}
                                } else {
                                    {t!("Never played")}
                                }
                            }
                        }
                    }
                    div { class: "flex flex-wrap items-center justify-end gap-2",
                        Button {
                            "data-part": "again",
                            "data-spatial": "focusable",
                            icon: Some(icons::REFRESH_CW),
                            on_press: {
                                let exclude = Some(game.id.clone());
                                move |_| roll_again(scope(), exclude.clone())
                            },
                            {t!("Pick again")}
                        }
                        Button {
                            "data-part": "open",
                            "data-spatial": "focusable",
                            on_press: {
                                let id = game.id.clone();
                                move |_| {
                                    on_close.call(());
                                    router.open_game(&id);
                                }
                            },
                            {t!("Open page")}
                        }
                        Button {
                            "data-part": "play",
                            "data-spatial": "focusable",
                            variant: ButtonVariant::Primary,
                            icon: Some(icons::PLAY),
                            on_press: {
                                let id = game.id.clone();
                                let title = game.title.clone();
                                move |_| {
                                    on_close.call(());
                                    if let Some(menus) = menus {
                                        menus.play(Target {
                                            game_id: id.clone(),
                                            title: title.clone(),
                                            entry_id: None,
                                        });
                                    } else {
                                        router.open_game(&id);
                                    }
                                }
                            },
                            {t!("Play")}
                        }
                    }
                } else {
                    p {
                        "data-part": "empty",
                        class: "py-6 text-center text-sm text-fg-subtle",
                        {t!("No games match this choice. Try a wider scope.")}
                    }
                }
            }
        }
    }
}
