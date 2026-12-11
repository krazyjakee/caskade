//! Side-by-side game comparison plugin (#232): adds a `Compare` bulk action
//! to `library.selection.actions` for 2–6 selected games and renders a
//! responsive comparison view with platforms, release dates, genres, and playtime.

use caskade_plugin_sdk::{
    Error, Plugin, host,
    i18n::{t, tf},
    json, ui,
};
use serde::Deserialize;
use serde_json::{Value, json as json_val};

const MIN_COMPARE: usize = 2;
const MAX_COMPARE: usize = 6;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameDetail {
    id: String,
    title: String,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    playtime_ms: u64,
}

fn load_ids() -> Result<Vec<String>, Error> {
    Ok(host::kv_json::<Vec<String>>("compare_ids")?.unwrap_or_default())
}

fn save_ids(ids: &[String]) -> Result<(), Error> {
    host::set_kv_json("compare_ids", &ids.to_vec())
}

fn format_hours(ms: u64) -> String {
    if ms == 0 {
        return t("Never played");
    }
    let hours = ms as f64 / 3_600_000.0;
    let num = if hours >= 10.0 {
        format!("{}", hours.round())
    } else {
        format!("{hours:.1}")
    };
    tf("{hours} h", &[("hours", &num)])
}

struct CompareGames;

impl Plugin for CompareGames {
    fn render(slot: &str, id: &str, _context: &ui::Context) -> Result<Vec<ui::Node>, Error> {
        if (slot, id) != ("views", "compare") {
            return Err(Error::new("no_ui", format!("unknown slot {slot}/{id}")));
        }
        let ids = load_ids()?;
        let mut nodes = vec![ui::heading(t("Compare games"))];
        if ids.len() < MIN_COMPARE {
            nodes.push(ui::note(t(
                "Select 2 to 6 games in the Library and press Compare to view them side by side.",
            )));
            return Ok(nodes);
        }

        let mut games: Vec<GameDetail> = Vec::new();
        for gid in ids.iter().take(MAX_COMPARE) {
            if let Ok(raw) = host::library_query(&json_val!({"game": gid}).to_string())
                && let Ok(detail) = json::from_str::<GameDetail>(&raw)
            {
                games.push(detail);
            }
        }
        if games.len() < MIN_COMPARE {
            nodes.push(ui::note(t(
                "Fewer than two selected games remain in the library.",
            )));
            return Ok(nodes);
        }

        let mut columns = vec![t("Detail")];
        columns.extend(games.iter().map(|g| g.title.clone()));

        let mut platforms_row = vec![t("Platforms")];
        platforms_row.extend(games.iter().map(|g| {
            if g.platforms.is_empty() {
                "—".into()
            } else {
                g.platforms.join(", ")
            }
        }));

        let mut release_row = vec![t("Release date")];
        release_row.extend(
            games
                .iter()
                .map(|g| g.release_date.clone().unwrap_or_else(|| "—".into())),
        );

        let mut genres_row = vec![t("Genres")];
        genres_row.extend(games.iter().map(|g| {
            if g.genres.is_empty() {
                "—".into()
            } else {
                g.genres.join(", ")
            }
        }));

        let mut playtime_row = vec![t("Playtime")];
        playtime_row.extend(games.iter().map(|g| format_hours(g.playtime_ms)));

        nodes.push(ui::Node::Table {
            caption: t("Side-by-side comparison"),
            columns,
            rows: vec![platforms_row, release_row, genres_row, playtime_row],
            row_headers: true,
        });

        let remove_buttons: Vec<ui::Node> = games
            .iter()
            .map(|g| ui::Node::Button {
                label: tf("Remove {title}", &[("title", &g.title)]),
                action: "remove".into(),
                value: json_val!(g.id),
                variant: ui::Variant::Secondary,
            })
            .collect();
        nodes.push(ui::Node::Stack {
            direction: ui::Direction::Row,
            gap: ui::Gap::Small,
            children: remove_buttons,
        });
        nodes.push(ui::button(t("Clear comparison"), "clear"));

        Ok(nodes)
    }

    fn act(
        slot: &str,
        id: &str,
        action: &str,
        value: &Value,
        context: &ui::Context,
    ) -> Result<ui::Outcome, Error> {
        match (slot, id, action) {
            ("library.selection.actions", "compare", "run") => {
                let count = context.game_ids.len();
                if !(MIN_COMPARE..=MAX_COMPARE).contains(&count) {
                    return Ok(ui::Outcome {
                        state: None,
                        notice: Some(t("Select between 2 and 6 games to compare.")),
                    });
                }
                save_ids(&context.game_ids)?;
                Ok(ui::Outcome {
                    state: None,
                    notice: Some(tf(
                        "Loaded {count} games into Compare games.",
                        &[("count", &count.to_string())],
                    )),
                })
            }
            ("views", "compare", "remove") => {
                let remove_id = value.as_str().unwrap_or("");
                let mut ids = load_ids()?;
                ids.retain(|id| id != remove_id);
                save_ids(&ids)?;
                Ok(ui::Outcome {
                    state: Some(context.state.clone()),
                    notice: None,
                })
            }
            ("views", "compare", "clear") => {
                save_ids(&[])?;
                Ok(ui::Outcome {
                    state: Some(context.state.clone()),
                    notice: Some(t("Cleared comparison.")),
                })
            }
            _ => Err(Error::new(
                "unknown_action",
                format!("unknown action {action}"),
            )),
        }
    }
}

caskade_plugin_sdk::export!(CompareGames);
