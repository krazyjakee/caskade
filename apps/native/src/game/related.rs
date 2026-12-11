//! Offline **More like this** shelf on the game page (#222).

use crate::data::use_query;
use crate::router::use_router;
use crate::ui::GameArt;
use caskade_core::db::{RelatedGame, RelatedReason};
use caskade_ui_data::Key as DataKey;
use caskade_ui_i18n::t;
use dioxus_native::prelude::*;

fn reason_label(reason: &RelatedReason) -> String {
    match reason {
        RelatedReason::SameSeries => t!("Same series"),
        RelatedReason::SharedGenre { genre } => genre.clone(),
        RelatedReason::SharedTag { tag } => tag.clone(),
        RelatedReason::SameEra { decade } => t!("{decade}s", decade = decade),
    }
}

#[component]
pub fn RelatedGamesShelf(game_id: String) -> Element {
    let router = use_router();
    let query = use_query(DataKey::Game(game_id.clone()), move |library| {
        let game_id = game_id.clone();
        async move { library.related(&game_id, false, 10).await }
    });
    let items: Vec<RelatedGame> = query
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok().cloned())
        .unwrap_or_default();
    if items.is_empty() {
        return rsx! {};
    }
    rsx! {
        section {
            "data-cs": "related-games",
            class: "mt-8",
            "aria-labelledby": "related-games-heading",
            h2 { id: "related-games-heading", class: "font-display text-xl font-semibold",
                {t!("More like this")}
            }
            div {
                "data-part": "row",
                class: "mt-4 flex gap-4 overflow-x-auto pb-2",
                for item in items {
                    {
                        let target_id = item.game.id.clone();
                        let game_title = item.game.title.clone();
                        let cover = crate::library::art_url(item.game.cover.as_ref());
                        let reason = reason_label(&item.reason);
                        rsx! {
                            button {
                                key: "{target_id}",
                                r#type: "button",
                                "data-part": "item",
                                "data-spatial": "focusable",
                                class: "flex w-40 shrink-0 flex-col gap-1.5 rounded-panel border border-border bg-surface-raised p-2 text-left transition-colors hover:border-border-strong",
                                onclick: move |_| {
                                    router.navigate(&format!("/games/{target_id}"));
                                },
                                div { class: "aspect-[2/3] w-full overflow-hidden rounded-control bg-surface-sunken",
                                    GameArt {
                                        image: cover,
                                        class: "h-full w-full object-cover".to_owned(),
                                    }
                                }
                                span {
                                    "data-part": "card-title",
                                    class: "truncate px-1 text-sm font-medium text-fg",
                                    "{game_title}"
                                }
                                p {
                                    "data-part": "reason",
                                    class: "truncate px-1 text-xs text-fg-subtle",
                                    "{reason}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
