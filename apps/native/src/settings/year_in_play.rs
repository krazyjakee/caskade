//! Local **Year in play** annual recap panel in Settings → Statistics (#224).

use crate::data::{DataSource, use_query};
use crate::ui::{Button, Select, SelectOption, icons};
use caskade_core::db::YearInPlay;
use caskade_ui_data::Key as DataKey;
use caskade_ui_i18n::{format, t};
use chrono::Datelike;
use dioxus_native::prelude::*;

#[component]
pub fn YearInPlaySection() -> Element {
    let source = use_context::<DataSource>();
    let current_year = chrono::Local::now().year();
    let years_query = use_query(DataKey::Sessions(None), move |library| async move {
        library.year_in_play_years().await
    });
    let years: Vec<i32> = years_query
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok().cloned())
        .unwrap_or_default();

    let mut selected_year = use_signal(move || current_year);
    if !years.is_empty() && !years.contains(&selected_year()) {
        selected_year.set(years[0]);
    }

    let year_val = selected_year();
    let recap_query = use_query(DataKey::Sessions(None), move |library| async move {
        library.year_in_play(year_val).await
    });
    let recap: Option<YearInPlay> = recap_query
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok().cloned());

    let mut export_notice = use_signal(|| None::<String>);

    let year_options: Vec<SelectOption> = years
        .iter()
        .map(|y| SelectOption::new(y.to_string(), y.to_string()))
        .collect();

    let on_export = {
        let library = source.library.clone();
        move |_| {
            let library = library.clone();
            let year = selected_year();
            spawn(async move {
                let title = t!("Choose folder for Year in play image");
                let folder = caskade_app::runtime::spawn_blocking(move || {
                    crate::dialogs::pick_folder(&title)
                })
                .await
                .ok()
                .flatten();
                let Some(folder) = folder else {
                    return;
                };
                let path = folder.join(format!("caskade-year-in-play-{year}.png"));
                let res = crate::data::change(async move {
                    library.year_in_play_export_png(year, path).await
                })
                .await;
                match res {
                    Ok(()) => {
                        export_notice.set(Some(t!("Saved your {year} summary card.", year = year)))
                    }
                    Err(err) => export_notice.set(Some(err.summary)),
                }
            });
        }
    };

    rsx! {
        section {
            "data-cs": "year-in-play",
            class: "mt-8 rounded-panel border border-border bg-surface-raised p-5",
            "aria-labelledby": "year-in-play-heading",
            div { class: "flex flex-wrap items-center justify-between gap-3",
                div {
                    h2 { id: "year-in-play-heading", class: "font-display text-lg font-semibold text-fg",
                        {t!("Your year in play")}
                    }
                    p { class: "text-xs text-fg-subtle",
                        {t!("Computed locally from your recorded play sessions across paired devices.")}
                    }
                }
                if !years.is_empty() {
                    div { class: "flex items-center gap-2",
                        Select {
                            label: t!("Year"),
                            value: Some(selected_year().to_string()),
                            options: year_options,
                            on_change: move |val: String| {
                                if let Ok(y) = val.parse::<i32>() {
                                    selected_year.set(y);
                                }
                            },
                        }
                        Button {
                            "data-part": "export",
                            "data-spatial": "focusable",
                            icon: Some(icons::DOWNLOAD),
                            on_press: on_export,
                            {t!("Save image…")}
                        }
                    }
                }
            }
            if let Some(msg) = export_notice() {
                p { role: "status", class: "mt-3 text-xs text-accent-alt", "{msg}" }
            }
            if years.is_empty() {
                p {
                    "data-part": "empty",
                    class: "mt-4 text-sm text-fg-subtle",
                    {t!("No recorded play sessions yet. Play games from Caskade to build your annual recap.")}
                }
            } else if let Some(summary) = recap {
                div {
                    "data-part": "stats",
                    class: "mt-4 grid grid-cols-[repeat(auto-fit,minmax(10rem,1fr))] gap-3",
                    div { class: "rounded-control border border-border bg-surface-base p-3",
                        p { class: "text-xs text-fg-subtle", {t!("Total playtime")} }
                        p { class: "mt-1 font-display text-lg font-semibold text-fg",
                            "{format::duration(summary.total_duration_ms)}"
                        }
                    }
                    div { class: "rounded-control border border-border bg-surface-base p-3",
                        p { class: "text-xs text-fg-subtle", {t!("Games played")} }
                        p { class: "mt-1 font-display text-lg font-semibold text-fg",
                            "{summary.games_played}"
                        }
                    }
                    div { class: "rounded-control border border-border bg-surface-base p-3",
                        p { class: "text-xs text-fg-subtle", {t!("Sessions")} }
                        p { class: "mt-1 font-display text-lg font-semibold text-fg",
                            "{summary.session_count}"
                        }
                    }
                    if let Some(oldest) = &summary.oldest_game {
                        div { class: "rounded-control border border-border bg-surface-base p-3",
                            p { class: "text-xs text-fg-subtle", {t!("Oldest game played")} }
                            p { class: "mt-1 truncate text-sm font-semibold text-fg",
                                "{oldest.title} ({oldest.release_year})"
                            }
                        }
                    }
                }
                if !summary.top_games.is_empty() {
                    div { class: "mt-4",
                        h3 { class: "text-xs font-semibold uppercase tracking-wide text-fg-subtle",
                            {t!("Most played")}
                        }
                        ul { "data-part": "top-games", class: "mt-2 flex flex-col gap-1.5",
                            for game in summary.top_games.iter().take(5) {
                                li {
                                    key: "{game.game_id}",
                                    class: "flex items-center justify-between gap-2 text-sm",
                                    span { class: "truncate text-fg", "{game.title}" }
                                    span { class: "shrink-0 font-mono text-xs text-fg-muted",
                                        "{format::duration(game.duration_ms)}"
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
