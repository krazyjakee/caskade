//! Retro hardware & frontend deploy plugin (#227): maps Caskade platforms to
//! MiSTer FPGA, Batocera, ES-DE, RetroPie, and SD-card folder layouts, checks
//! format compatibility, and manages staged deployments safely without touching
//! the source archive.

use caskade_plugin_sdk::{
    Error, Plugin, host,
    i18n::{t, tf},
    json, ui,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as json_val};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum TargetKind {
    Mister,
    Batocera,
    Esde,
    Retropie,
    Sdcard,
}

impl TargetKind {
    fn from_str(s: &str) -> Self {
        match s {
            "mister" => Self::Mister,
            "esde" => Self::Esde,
            "retropie" => Self::Retropie,
            "sdcard" => Self::Sdcard,
            _ => Self::Batocera,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Mister => "mister",
            Self::Batocera => "batocera",
            Self::Esde => "esde",
            Self::Retropie => "retropie",
            Self::Sdcard => "sdcard",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mister => "MiSTer FPGA",
            Self::Batocera => "Batocera",
            Self::Esde => "ES-DE",
            Self::Retropie => "RetroPie",
            Self::Sdcard => "SD card",
        }
    }

    /// Maps a Caskade platform name to this target's ROM folder name.
    fn folder_for_platform(self, platform: &str) -> &'static str {
        let p = platform.to_ascii_lowercase();
        if p.contains("genesis") || p.contains("mega drive") {
            match self {
                Self::Mister => "games/Genesis",
                Self::Batocera | Self::Esde | Self::Retropie | Self::Sdcard => "roms/megadrive",
            }
        } else if p.contains("snes") || p.contains("super nintendo") {
            match self {
                Self::Mister => "games/SNES",
                _ => "roms/snes",
            }
        } else if p.contains("nes") {
            match self {
                Self::Mister => "games/NES",
                _ => "roms/nes",
            }
        } else if p.contains("n64") || p.contains("nintendo 64") {
            match self {
                Self::Mister => "games/N64",
                _ => "roms/n64",
            }
        } else if p.contains("playstation") || p.contains("ps1") || p.contains("psx") {
            match self {
                Self::Mister => "games/PSX",
                _ => "roms/psx",
            }
        } else if p.contains("gba") || p.contains("game boy advance") {
            match self {
                Self::Mister => "games/GBA",
                _ => "roms/gba",
            }
        } else if p.contains("arcade") || p.contains("mame") {
            match self {
                Self::Mister => "_Arcade",
                _ => "roms/mame",
            }
        } else {
            match self {
                Self::Mister => "games/Other",
                _ => "roms/other",
            }
        }
    }

    /// Compatible extensions for this target on the given platform.
    fn compatible_formats(self, platform: &str) -> &'static [&'static str] {
        let p = platform.to_ascii_lowercase();
        if p.contains("psx") || p.contains("playstation") {
            match self {
                Self::Mister => &["chd", "cue", "bin"],
                _ => &["chd", "pbp", "cue", "iso"],
            }
        } else if p.contains("snes") || p.contains("super nintendo") {
            &["sfc", "smc", "zip"]
        } else if p.contains("genesis") || p.contains("mega drive") {
            &["md", "gen", "bin", "zip"]
        } else if p.contains("n64") || p.contains("nintendo 64") {
            &["z64", "n64", "v64", "zip"]
        } else if p.contains("gba") || p.contains("game boy advance") {
            &["gba", "zip"]
        } else {
            &["zip", "chd", "iso", "bin"]
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StagedGame {
    game_id: String,
    title: String,
    platform: String,
    target_folder: String,
    compatible_formats: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameInfo {
    id: String,
    title: String,
    #[serde(default)]
    platforms: Vec<String>,
}

fn load_staged() -> Result<Vec<StagedGame>, Error> {
    Ok(host::kv_json::<Vec<StagedGame>>("staged")?.unwrap_or_default())
}

fn save_staged(items: &[StagedGame]) -> Result<(), Error> {
    host::set_kv_json("staged", &items.to_vec())
}

fn active_target(state: &Value) -> TargetKind {
    if let Some(s) = state.get("target").and_then(Value::as_str) {
        return TargetKind::from_str(s);
    }
    if let Ok(Some(cfg)) = host::settings::<Value>()
        && let Some(s) = cfg.get("target").and_then(Value::as_str)
    {
        return TargetKind::from_str(s);
    }
    TargetKind::Batocera
}

struct RetroDeploy;

impl Plugin for RetroDeploy {
    fn render(slot: &str, id: &str, context: &ui::Context) -> Result<Vec<ui::Node>, Error> {
        if (slot, id) != ("views", "deploy") {
            return Err(Error::new("no_ui", format!("unknown slot {slot}/{id}")));
        }
        let target = active_target(&context.state);
        let staged = load_staged()?;
        let mut nodes = vec![
            ui::heading(t("Retro hardware & frontend deploy")),
            ui::paragraph(t(
                "Map Caskade platforms to MiSTer FPGA, Batocera, ES-DE, RetroPie, or an SD card, verify compatible formats, and stage games without touching your source archive.",
            )),
            ui::segmented(
                t("Target device"),
                "target",
                target.as_str(),
                [
                    ("mister", "MiSTer FPGA"),
                    ("batocera", "Batocera"),
                    ("esde", "ES-DE"),
                    ("retropie", "RetroPie"),
                    ("sdcard", "SD card"),
                ],
            ),
        ];

        if staged.is_empty() {
            nodes.push(ui::note(t(
                "No games staged yet. Use “Stage for retro device” from any game's menu to add it here.",
            )));
        } else {
            nodes.push(ui::Node::Table {
                caption: tf("Staged for {target}", &[("target", target.label())]),
                columns: vec![
                    t("Game"),
                    t("Platform"),
                    t("Target folder"),
                    t("Accepted formats"),
                ],
                rows: staged
                    .iter()
                    .map(|g| {
                        vec![
                            g.title.clone(),
                            g.platform.clone(),
                            target.folder_for_platform(&g.platform).to_owned(),
                            target.compatible_formats(&g.platform).join(", "),
                        ]
                    })
                    .collect(),
                row_headers: true,
            });
            nodes.push(ui::button(t("Clear staged list"), "clear"));
        }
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
            ("game.actions", "deploy-game", "run") => {
                let game_id = context
                    .game_id
                    .as_deref()
                    .ok_or_else(|| Error::new("no_game", "missing game id"))?;
                let target = active_target(&context.state);
                let info: GameInfo = json::from_str(&host::library_query(
                    &json_val!({"game": game_id}).to_string(),
                )?)?;
                let platform = info
                    .platforms
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Other".to_owned());
                let mut staged = load_staged()?;
                if !staged.iter().any(|s| s.game_id == info.id) {
                    staged.push(StagedGame {
                        game_id: info.id,
                        title: info.title.clone(),
                        target_folder: target.folder_for_platform(&platform).to_owned(),
                        compatible_formats: target.compatible_formats(&platform).join(", "),
                        platform,
                    });
                    save_staged(&staged)?;
                }
                Ok(ui::Outcome {
                    state: None,
                    notice: Some(tf(
                        "Staged {title} for {target}",
                        &[("title", &info.title), ("target", target.label())],
                    )),
                })
            }
            ("views", "deploy", "target") => {
                let next = value.as_str().unwrap_or("batocera");
                Ok(ui::Outcome {
                    state: Some(json_val!({ "target": next })),
                    notice: None,
                })
            }
            ("views", "deploy", "clear") => {
                save_staged(&[])?;
                Ok(ui::Outcome {
                    state: Some(context.state.clone()),
                    notice: Some(t("Cleared staged retro deployments.")),
                })
            }
            _ => Err(Error::new(
                "unknown_action",
                format!("unknown action {action}"),
            )),
        }
    }

    fn request(method: &str, payload: &str) -> Result<String, Error> {
        match method {
            "resolveMapping" => {
                let req: Value = json::from_str(payload)?;
                let target = TargetKind::from_str(
                    req.get("target")
                        .and_then(Value::as_str)
                        .unwrap_or("batocera"),
                );
                let platform = req
                    .get("platform")
                    .and_then(Value::as_str)
                    .unwrap_or("Other");
                let ext = req.get("extension").and_then(Value::as_str).unwrap_or("");
                let formats = target.compatible_formats(platform);
                let compatible = ext.is_empty()
                    || formats
                        .iter()
                        .any(|f| f.eq_ignore_ascii_case(ext.trim_start_matches('.')));
                json::to_string(&json_val!({
                    "target": target.as_str(),
                    "folder": target.folder_for_platform(platform),
                    "compatibleFormats": formats,
                    "compatible": compatible,
                }))
            }
            _ => Err(Error::new(
                "unknown_method",
                format!("unknown method {method}"),
            )),
        }
    }
}

caskade_plugin_sdk::export!(RetroDeploy);
