//! Game manuals & PDF magazines plugin (#230): attaches manuals to games,
//! tracks magazine issues with page-level bidirectional game links, remembers
//! the last opened page, and exposes attached manuals for the companion second screen (#226).

use caskade_plugin_sdk::{
    Error, Plugin, host,
    i18n::{t, tf},
    json, ui,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as json_val};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManualAttachment {
    id: String,
    game_id: String,
    title: String,
    file_name: String,
    page_count: u32,
    last_page: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MagazineLink {
    issue_title: String,
    page: u32,
    game_id: String,
    game_title: String,
    note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LibraryIndex {
    manuals: Vec<ManualAttachment>,
    magazine_links: Vec<MagazineLink>,
}

fn load_index() -> Result<LibraryIndex, Error> {
    Ok(host::kv_json::<LibraryIndex>("index")?.unwrap_or_default())
}

fn save_index(index: &LibraryIndex) -> Result<(), Error> {
    host::set_kv_json("index", index)
}

struct ManualsMagazines;

impl Plugin for ManualsMagazines {
    fn render(slot: &str, id: &str, context: &ui::Context) -> Result<Vec<ui::Node>, Error> {
        let index = load_index()?;
        match (slot, id) {
            ("game.details.tabs", "manuals") => {
                let game_id = context.game_id.as_deref().unwrap_or("");
                let manuals: Vec<&ManualAttachment> = index
                    .manuals
                    .iter()
                    .filter(|m| m.game_id == game_id)
                    .collect();
                let links: Vec<&MagazineLink> = index
                    .magazine_links
                    .iter()
                    .filter(|l| l.game_id == game_id)
                    .collect();
                let mut nodes = vec![ui::heading(t("Manuals & magazine coverage"))];
                if manuals.is_empty() && links.is_empty() {
                    nodes.push(ui::note(t(
                        "No manuals or magazine pages linked to this game yet.",
                    )));
                    return Ok(nodes);
                }
                if !manuals.is_empty() {
                    nodes.push(ui::Node::Table {
                        caption: t("Attached manuals"),
                        columns: vec![t("Title"), t("File"), t("Bookmark")],
                        rows: manuals
                            .iter()
                            .map(|m| {
                                vec![
                                    m.title.clone(),
                                    m.file_name.clone(),
                                    tf(
                                        "Page {page} of {total}",
                                        &[
                                            ("page", &m.last_page.to_string()),
                                            ("total", &m.page_count.to_string()),
                                        ],
                                    ),
                                ]
                            })
                            .collect(),
                        row_headers: true,
                    });
                }
                if !links.is_empty() {
                    nodes.push(ui::Node::Table {
                        caption: t("Magazine pages"),
                        columns: vec![t("Issue"), t("Page"), t("Note")],
                        rows: links
                            .iter()
                            .map(|l| {
                                vec![l.issue_title.clone(), l.page.to_string(), l.note.clone()]
                            })
                            .collect(),
                        row_headers: true,
                    });
                }
                Ok(nodes)
            }
            ("views", "magazines") => {
                let mut nodes = vec![
                    ui::heading(t("Manuals & magazines")),
                    ui::paragraph(t(
                        "Browse attached PDF manuals and magazine issues linked to games in your library.",
                    )),
                ];
                if index.manuals.is_empty() && index.magazine_links.is_empty() {
                    nodes.push(ui::note(t(
                        "No manuals or magazines added yet. Attach a manual on any game page or link a magazine issue.",
                    )));
                } else {
                    nodes.push(ui::Node::Stats {
                        label: Some(t("Collection")),
                        items: vec![
                            ui::Stat {
                                label: t("Attached manuals"),
                                value: index.manuals.len().to_string(),
                            },
                            ui::Stat {
                                label: t("Linked magazine pages"),
                                value: index.magazine_links.len().to_string(),
                            },
                        ],
                    });
                    if !index.magazine_links.is_empty() {
                        nodes.push(ui::Node::Table {
                            caption: t("Linked magazine issues"),
                            columns: vec![t("Issue"), t("Page"), t("Game"), t("Note")],
                            rows: index
                                .magazine_links
                                .iter()
                                .map(|l| {
                                    vec![
                                        l.issue_title.clone(),
                                        l.page.to_string(),
                                        l.game_title.clone(),
                                        l.note.clone(),
                                    ]
                                })
                                .collect(),
                            row_headers: true,
                        });
                    }
                }
                Ok(nodes)
            }
            _ => Err(Error::new("no_ui", format!("unknown slot {slot}/{id}"))),
        }
    }

    fn request(method: &str, payload: &str) -> Result<String, Error> {
        let mut index = load_index()?;
        match method {
            "attachManual" => {
                let manual: ManualAttachment = json::from_str(payload)?;
                index.manuals.retain(|m| m.id != manual.id);
                index.manuals.push(manual.clone());
                save_index(&index)?;
                json::to_string(&manual)
            }
            "bookmarkPage" => {
                let req: Value = json::from_str(payload)?;
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                let page = req.get("page").and_then(Value::as_u64).unwrap_or(1) as u32;
                if let Some(m) = index.manuals.iter_mut().find(|m| m.id == id) {
                    m.last_page = page.clamp(1, m.page_count.max(1));
                    let updated = m.clone();
                    save_index(&index)?;
                    return json::to_string(&updated);
                }
                Err(Error::new("not_found", "manual not found"))
            }
            "linkMagazinePage" => {
                let link: MagazineLink = json::from_str(payload)?;
                index.magazine_links.push(link.clone());
                save_index(&index)?;
                json::to_string(&link)
            }
            "manualsForGame" => {
                let req: Value = json::from_str(payload)?;
                let game_id = req.get("gameId").and_then(Value::as_str).unwrap_or("");
                let items: Vec<&ManualAttachment> = index
                    .manuals
                    .iter()
                    .filter(|m| m.game_id == game_id)
                    .collect();
                json::to_string(&json_val!({ "manuals": items }))
            }
            _ => Err(Error::new(
                "unknown_method",
                format!("unknown method {method}"),
            )),
        }
    }
}

caskade_plugin_sdk::export!(ManualsMagazines);
