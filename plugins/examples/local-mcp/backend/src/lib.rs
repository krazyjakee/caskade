//! Opt-in local MCP server companion plugin (#228): displays loopback status,
//! available MCP tools, and client setup instructions while the host's
//! `caskade_app::mcp_server` enforces loopback binding and bearer-token auth.

use caskade_plugin_sdk::{
    Error, Plugin, host,
    i18n::{t, tf},
    ui,
};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct McpSettings {
    enabled: bool,
    port: Option<u16>,
}

struct LocalMcp;

impl Plugin for LocalMcp {
    fn render(slot: &str, id: &str, _context: &ui::Context) -> Result<Vec<ui::Node>, Error> {
        if (slot, id) != ("views", "mcp") {
            return Err(Error::new("no_ui", format!("unknown slot {slot}/{id}")));
        }
        let cfg = host::settings::<McpSettings>()?.unwrap_or_default();
        let port = cfg.port.unwrap_or(48921);
        let status_badge = if cfg.enabled {
            ui::Node::Badge {
                text: tf(
                    "Listening on 127.0.0.1:{port}",
                    &[("port", &port.to_string())],
                ),
                tone: ui::Tone::Success,
            }
        } else {
            ui::Node::Badge {
                text: t("Disabled (opt-in)"),
                tone: ui::Tone::Neutral,
            }
        };
        Ok(vec![
            ui::heading(t("Local MCP server")),
            status_badge,
            ui::paragraph(t(
                "Binds strictly to loopback (127.0.0.1) and requires a bearer token stored in Caskade's encrypted local secret store. Secrets are never exposed to MCP clients.",
            )),
            ui::Node::Table {
                caption: t("Available MCP tools"),
                columns: vec![t("Tool"), t("Purpose"), t("Example prompt")],
                rows: vec![
                    vec![
                        "search_games".into(),
                        t("Search titles, platforms, and filters"),
                        t("“Find my unplayed RPGs on SNES”"),
                    ],
                    vec![
                        "get_game".into(),
                        t("Inspect details, releases, and personal notes"),
                        t("“Summarise my notes for Hollow Knight”"),
                    ],
                    vec![
                        "library_stats".into(),
                        t("Read total games and playtime"),
                        t("“How many emulated games are installed?”"),
                    ],
                    vec![
                        "update_game_notes".into(),
                        t("Write personal notes for the active account"),
                        t("“Save the level 4 password to my Castlevania notes”"),
                    ],
                    vec![
                        "update_game_controls".into(),
                        t("Write button labels and combos"),
                        t("“Fill in SNES controls for Super Metroid”"),
                    ],
                    vec![
                        "save_user_theme".into(),
                        t("Generate a validated custom Caskade theme"),
                        t("“Create a warm retro amber theme using --cs-* tokens”"),
                    ],
                ],
                row_headers: true,
            },
        ])
    }
}

caskade_plugin_sdk::export!(LocalMcp);
