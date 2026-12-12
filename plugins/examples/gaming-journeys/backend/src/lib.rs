//! Shareable Gaming Journeys plugin (#231): ordered, annotated playlists
//! with per-step curator notes and portable manifest export/import that matches
//! owned library games while marking unowned steps cleanly.

use caskade_plugin_sdk::{
    Error, Plugin, host,
    i18n::{t, tf},
    json, ui,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as json_val};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JourneyStep {
    title: String,
    #[serde(default)]
    game_id: Option<String>,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journey {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    steps: Vec<JourneyStep>,
}

#[derive(Deserialize)]
struct GamePage {
    items: Vec<LibraryGame>,
}

#[derive(Deserialize)]
struct LibraryGame {
    id: String,
    title: String,
}

fn load_journeys() -> Result<Vec<Journey>, Error> {
    Ok(host::kv_json::<Vec<Journey>>("journeys")?.unwrap_or_default())
}

fn save_journeys(list: &[Journey]) -> Result<(), Error> {
    host::set_kv_json("journeys", &list.to_vec())
}

fn match_library_game_by_title(title: &str) -> Option<String> {
    let raw =
        host::library_query(&json_val!({ "games": { "query": title, "limit": 10 } }).to_string())
            .ok()?;
    let page: GamePage = json::from_str(&raw).ok()?;
    page.items
        .into_iter()
        .find(|g| g.title.eq_ignore_ascii_case(title))
        .map(|g| g.id)
}

struct GamingJourneys;

impl Plugin for GamingJourneys {
    fn render(slot: &str, id: &str, _context: &ui::Context) -> Result<Vec<ui::Node>, Error> {
        if (slot, id) != ("views", "journeys") {
            return Err(Error::new("no_ui", format!("unknown slot {slot}/{id}")));
        }
        let journeys = load_journeys()?;
        let mut nodes = vec![
            ui::heading(t("Gaming Journeys")),
            ui::paragraph(t(
                "Ordered game playlists with curator notes. Export and share a journey manifest; Caskade matches steps against each player's own library.",
            )),
        ];
        if journeys.is_empty() {
            nodes.push(ui::note(t(
                "No journeys yet. Use “Add to current journey” from any game's menu to start one.",
            )));
            return Ok(nodes);
        }
        for j in &journeys {
            nodes.push(ui::Node::Table {
                caption: j.name.clone(),
                columns: vec![t("#"), t("Game"), t("Status"), t("Curator note")],
                rows: j
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(idx, step)| {
                        vec![
                            (idx + 1).to_string(),
                            step.title.clone(),
                            if step.game_id.is_some() {
                                t("In library")
                            } else {
                                t("Not in your library")
                            },
                            step.note.clone(),
                        ]
                    })
                    .collect(),
                row_headers: false,
            });
        }
        Ok(nodes)
    }

    fn act(
        slot: &str,
        id: &str,
        action: &str,
        _value: &Value,
        context: &ui::Context,
    ) -> Result<ui::Outcome, Error> {
        if (slot, id, action) == ("game.actions", "add-to-journey", "run") {
            let game_id = context
                .game_id
                .clone()
                .ok_or_else(|| Error::new("no_game", "missing game id"))?;
            let title = context
                .game_title
                .clone()
                .unwrap_or_else(|| game_id.clone());
            let mut journeys = load_journeys()?;
            if journeys.is_empty() {
                journeys.push(Journey {
                    id: "default".into(),
                    name: t("My first journey"),
                    description: String::new(),
                    steps: Vec::new(),
                });
            }
            let current = &mut journeys[0];
            if !current
                .steps
                .iter()
                .any(|s| s.game_id.as_deref() == Some(game_id.as_str()))
            {
                current.steps.push(JourneyStep {
                    title: title.clone(),
                    game_id: Some(game_id),
                    note: String::new(),
                });
            }
            save_journeys(&journeys)?;
            return Ok(ui::Outcome {
                state: None,
                notice: Some(tf("Added {title} to your journey.", &[("title", &title)])),
            });
        }
        Err(Error::new(
            "unknown_action",
            format!("unknown action {action}"),
        ))
    }

    fn request(method: &str, payload: &str) -> Result<String, Error> {
        let mut journeys = load_journeys()?;
        match method {
            "exportJourney" => {
                let req: Value = json::from_str(payload)?;
                let id = req.get("id").and_then(Value::as_str).unwrap_or("default");
                let journey = journeys
                    .iter()
                    .find(|j| j.id == id)
                    .ok_or_else(|| Error::new("not_found", "journey not found"))?;
                // Strip local device game_ids for portable sharing.
                let portable = Journey {
                    id: journey.id.clone(),
                    name: journey.name.clone(),
                    description: journey.description.clone(),
                    steps: journey
                        .steps
                        .iter()
                        .map(|s| JourneyStep {
                            title: s.title.clone(),
                            game_id: None,
                            note: s.note.clone(),
                        })
                        .collect(),
                };
                json::to_string(&json_val!({ "version": 1, "journey": portable }))
            }
            "importJourney" => {
                let bundle: Value = json::from_str(payload)?;
                let mut journey: Journey = json::from_str(
                    &bundle
                        .get("journey")
                        .ok_or_else(|| Error::new("invalid", "missing journey field"))?
                        .to_string(),
                )?;
                for step in &mut journey.steps {
                    step.game_id = match_library_game_by_title(&step.title);
                }
                journeys.retain(|j| j.id != journey.id);
                journeys.push(journey.clone());
                save_journeys(&journeys)?;
                json::to_string(&journey)
            }
            _ => Err(Error::new(
                "unknown_method",
                format!("unknown method {method}"),
            )),
        }
    }
}

caskade_plugin_sdk::export!(GamingJourneys);
