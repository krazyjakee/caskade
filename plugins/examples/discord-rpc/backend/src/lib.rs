//! Opt-in Discord Rich Presence plugin (#229): listens to `game.started` and
//! `game.exited`, respects hidden-game and platform privacy settings, and emits
//! formatted presence updates for the local Discord IPC bridge (`caskade_app::discord_rpc`).

use caskade_plugin_sdk::{
    Error, Plugin, host,
    i18n::{t, tf},
    json, payloads, ui,
};
use serde::{Deserialize, Serialize};
use serde_json::json as json_val;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    enabled: bool,
    suppress_hidden_games: Option<bool>,
    show_platform: Option<bool>,
    show_elapsed_time: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameRecord {
    title: String,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivePresence {
    game_id: String,
    title: String,
    platform: Option<String>,
}

struct DiscordRpc;

impl Plugin for DiscordRpc {
    fn on_event(name: &str, payload: &str) {
        let cfg = host::settings::<Settings>()
            .ok()
            .flatten()
            .unwrap_or_default();
        if !cfg.enabled {
            return;
        }
        match name {
            "game.started" => {
                let Ok(session) = json::event::<payloads::GameSession>(payload) else {
                    return;
                };
                let Ok(raw) =
                    host::library_query(&json_val!({"game": session.game_id}).to_string())
                else {
                    return;
                };
                let Ok(game) = json::from_str::<GameRecord>(&raw) else {
                    return;
                };
                if game.hidden && cfg.suppress_hidden_games.unwrap_or(true) {
                    let _ = host::kv_delete("active");
                    return;
                }
                let platform = if cfg.show_platform.unwrap_or(true) {
                    game.platforms.first().cloned()
                } else {
                    None
                };
                let active = ActivePresence {
                    game_id: session.game_id,
                    title: game.title,
                    platform,
                };
                let _ = host::set_kv_json("active", &active);
                let _ = host::emit(
                    "discord.presence.update",
                    &json_val!({
                        "title": active.title,
                        "platform": active.platform,
                        "showElapsedTime": cfg.show_elapsed_time.unwrap_or(true),
                    })
                    .to_string(),
                );
            }
            "game.exited" => {
                let _ = host::kv_delete("active");
                let _ = host::emit("discord.presence.clear", "{}");
            }
            _ => {}
        }
    }

    fn render(slot: &str, id: &str, _context: &ui::Context) -> Result<Vec<ui::Node>, Error> {
        if (slot, id) != ("views", "discord") {
            return Err(Error::new("no_ui", format!("unknown slot {slot}/{id}")));
        }
        let cfg = host::settings::<Settings>()?.unwrap_or_default();
        let active = host::kv_json::<ActivePresence>("active")?;
        let mut nodes = vec![
            ui::heading(t("Discord Rich Presence")),
            ui::Node::Badge {
                text: if cfg.enabled {
                    t("Enabled")
                } else {
                    t("Off by default")
                },
                tone: if cfg.enabled {
                    ui::Tone::Success
                } else {
                    ui::Tone::Neutral
                },
            },
        ];
        if let Some(p) = active {
            let line = match p.platform {
                Some(ref plat) => tf(
                    "Playing {title} on {platform}",
                    &[("title", &p.title), ("platform", plat)],
                ),
                None => tf("Playing {title}", &[("title", &p.title)]),
            };
            nodes.push(ui::paragraph(line));
        } else {
            nodes.push(ui::note(t(
                "No active Discord presence. Start any game from Caskade while Discord is running locally.",
            )));
        }
        Ok(nodes)
    }
}

caskade_plugin_sdk::export!(DiscordRpc);
