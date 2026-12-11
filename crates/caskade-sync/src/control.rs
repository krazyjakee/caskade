//! Companion remote-control wire messages over `caskade/sync/1`
//! ([`crate::Purpose::Control`]).
//!
//! Each message is one JSON object per line over the session's bidirectional
//! stream (`FrameReader` / `FrameWriter`), bounded on both sides so neither a
//! command nor a library page can grow without limit.

use serde::{Deserialize, Serialize};

/// Longest command line accepted from a companion peer.
pub const MAX_COMMAND_BYTES: usize = 4096;

/// Longest event line accepted from a desktop host (a bounded page of library
/// summaries or a state snapshot).
pub const MAX_EVENT_BYTES: usize = 256 * 1024;

/// Maximum number of games returned in one `ListGames` page.
pub const MAX_GAMES_PAGE: u32 = 200;

/// System power action a paired companion can request on a desktop host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PowerAction {
    Sleep,
    Reboot,
    Shutdown,
}

/// Which remote power actions a desktop host supports and permits for paired
/// companions right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PowerCapabilities {
    pub sleep: bool,
    pub reboot: bool,
    pub shutdown: bool,
}

impl PowerCapabilities {
    /// Returns `true` when no remote power action is currently available.
    pub const fn is_empty(&self) -> bool {
        !self.sleep && !self.reboot && !self.shutdown
    }

    /// Returns `true` when `action` is currently available.
    pub const fn supports(&self, action: PowerAction) -> bool {
        match action {
            PowerAction::Sleep => self.sleep,
            PowerAction::Reboot => self.reboot,
            PowerAction::Shutdown => self.shutdown,
        }
    }
}

/// Commands sent from a paired companion device to a Caskade instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CompanionCommand {
    /// Request the current instance state snapshot.
    GetState,
    /// Request a page of library game summaries visible to the active account.
    ListGames {
        #[serde(default)]
        offset: u32,
        #[serde(default)]
        limit: u32,
    },
    /// Toggle favourite state for a library game.
    ToggleFavourite { game_id: String },
    /// Start a game through Caskade's launch pipeline (age limits, PINs and
    /// saves still apply on the host).
    LaunchGame { game_id: String },
    /// Stop the running game on the connected instance.
    StopGame {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        game_id: Option<String>,
    },
    /// Switch between desktop mode and fullscreen console mode.
    SetConsoleMode { enabled: bool },
    /// Deliver a normalised `caskade-input` action (`nav.up`, `confirm`,
    /// `back`, `details`, `search`, `menu`, `view`, `tab.prev`, `tab.next`,
    /// `page.prev`, `page.next`, `guide`).
    PadAction { action: String },
    /// Navigate the Caskade window to a top-level route (`/`, `/library`,
    /// `/collections`, `/store`, `/settings`, `/activity`).
    OpenView { route: String },
    /// Request an immediate library sync round with this peer.
    SyncNow,
    /// Request a host OS power action (`sleep`, `reboot`, `shutdown`).
    PowerAction { action: PowerAction },
    /// Ask the host to install from `url` (an HTTP(S) URL, a magnet link or
    /// a `caskade://install?url=…` link, e.g. scanned from a QR code). The
    /// host only queues an install request for its user to confirm.
    RequestInstall { url: String },
    /// Enter the four-digit code a stream client (the phone's Moonlight)
    /// shows while it pairs with this host's streaming host. The host enters
    /// it for the one device waiting to pair.
    PairStream { code: String },
    /// Update the active account's personal notes for `game_id` from the
    /// companion second screen (#226).
    UpdateGameNotes { game_id: String, notes: String },
}

/// Why a [`CompanionEvent::CommandResult`] refused a command, for companions
/// to act on (`code`); `message` stays the text for people.
pub mod result_code {
    /// Remote control (`core.sync.remotePlay`) is off, or the host can't take
    /// that request.
    pub const DISABLED: &str = "disabled";
    /// Nobody is signed in on the host, or the account may not do that.
    pub const FORBIDDEN: &str = "forbidden";
    /// The URL isn't one the host accepts from a companion.
    pub const INVALID_URL: &str = "invalidUrl";
    /// The host couldn't queue the request.
    pub const UNAVAILABLE: &str = "unavailable";
    /// `PairStream`: this device isn't hosting streams.
    pub const NOT_HOSTING: &str = "notHosting";
    /// `PairStream`: no device is waiting to pair with the streaming host.
    pub const NO_PAIR_REQUEST: &str = "noPairRequest";
    /// `PairStream`: several devices are waiting to pair, so the code must be
    /// entered on the host itself.
    pub const SEVERAL_PAIR_REQUESTS: &str = "severalPairRequests";
    /// `PairStream`: the code isn't four digits.
    pub const INVALID_CODE: &str = "invalidCode";
    /// `UpdateGameNotes`: the note body exceeds the allowed length or the game doesn't exist.
    pub const INVALID_NOTES: &str = "invalidNotes";
}

/// One labelled button on a game's original controller diagram (#215, #226).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondScreenButton {
    pub button: String,
    pub label: String,
}

/// One multi-button move or combo shown on the second screen (#215, #226).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondScreenCombo {
    pub sequence: String,
    pub description: String,
}

/// Per-game controls summary sent to the companion second screen (#215, #226).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecondScreenControls {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<SecondScreenButton>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combos: Vec<SecondScreenCombo>,
}

/// Recent or featured achievement entry on the companion second screen (#226).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondScreenAchievement {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub unlocked: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hardcore: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at_ms: Option<i64>,
}

/// Achievement summary for the running game on the companion second screen (#226).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecondScreenAchievements {
    pub unlocked: u32,
    pub total: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardcore_unlocked: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<SecondScreenAchievement>,
}

/// Reference to a game manual attached to the running game (#226, #230).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondScreenManual {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<u32>,
}

/// Live context for the currently running game pushed to paired companions as
/// a second screen (#226).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecondScreenState {
    pub game_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<SecondScreenControls>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_cheats: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achievements: Option<SecondScreenAchievements>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manuals: Vec<SecondScreenManual>,
}

/// Live state snapshot of a connected Caskade instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceState {
    pub device_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_account: Option<String>,
    pub console_mode: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_game_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_session_id: Option<String>,
    /// Host wired/wireless MAC addresses for Wake-on-LAN.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wol_macs: Vec<String>,
    /// Remote power actions the host currently allows from companions.
    #[serde(default, skip_serializing_if = "PowerCapabilities::is_empty")]
    pub power_capabilities: PowerCapabilities,
    /// Whether [`CompanionCommand::RequestInstall`] is accepted right now:
    /// remote control is on and the active account may install.
    #[serde(default, skip_serializing_if = "is_false")]
    pub can_request_install: bool,
    /// The id stream clients (Moonlight) know this device's streaming host
    /// by, its `/serverinfo` `uniqueid`, while it hosts and answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_host_id: Option<String>,
    /// Whether [`CompanionCommand::PairStream`] is accepted right now: the
    /// device hosts streams, remote control is on and an admin is signed in.
    #[serde(default, skip_serializing_if = "is_false")]
    pub can_pair_stream: bool,
    /// Live second-screen payload while a game is running on the host (#226).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_screen: Option<Box<SecondScreenState>>,
}

const fn is_false(value: &bool) -> bool {
    !*value
}

/// High-level availability status of a game on the host instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompanionGameStatus {
    Installed,
    Available,
    Emulated,
    Missing,
}

/// Compact library summary sent to a paired companion app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionGame {
    pub id: String,
    pub title: String,
    pub platform: String,
    pub source: String,
    pub status: CompanionGameStatus,
    pub playtime_ms: u64,
    pub favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The game's app name on this device's streaming host, for a stream
    /// client to start it by, while the host offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_app: Option<String>,
}

/// Events and replies sent from a Caskade host back to the paired companion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CompanionEvent {
    /// Current state snapshot (sent on connect, on `GetState`, and whenever
    /// running game, active account, or console mode changes).
    State(InstanceState),
    /// Page of games answering `ListGames`.
    Games {
        games: Vec<CompanionGame>,
        total: u64,
    },
    /// Outcome of a control command.
    CommandResult {
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        /// Why it was refused, one of [`result_code`]; set by commands that
        /// document codes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        /// The host's install request a `RequestInstall` queued.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
    },
}

impl CompanionEvent {
    /// A command that succeeded.
    pub fn done() -> Self {
        Self::CommandResult {
            ok: true,
            message: None,
            code: None,
            request_id: None,
        }
    }

    /// A command that failed, with the reason for people.
    pub fn failed(message: impl Into<String>) -> Self {
        Self::CommandResult {
            ok: false,
            message: Some(message.into()),
            code: None,
            request_id: None,
        }
    }

    /// A command refused for `code` (one of [`result_code`]), with the reason
    /// for people.
    pub fn refused(code: &str, message: impl Into<String>) -> Self {
        Self::CommandResult {
            ok: false,
            message: Some(message.into()),
            code: Some(code.to_owned()),
            request_id: None,
        }
    }
}

/// Normalises a `route` requested by a companion into an allowlisted Caskade
/// top-level route, or `None` if it isn't permitted.
pub fn normalize_route(route: &str) -> Option<&'static str> {
    match route.trim() {
        "/" | "/home" => Some("/"),
        "/library" => Some("/library"),
        "/collections" => Some("/collections"),
        "/store" => Some("/store"),
        "/settings" => Some("/settings"),
        "/activity" => Some("/activity"),
        _ => None,
    }
}

/// Allowlisted `caskade-input` action wire names accepted over `Purpose::Control`.
pub const ALLOWED_PAD_ACTIONS: &[&str] = &[
    "nav.up",
    "nav.down",
    "nav.left",
    "nav.right",
    "confirm",
    "back",
    "details",
    "search",
    "menu",
    "view",
    "tab.prev",
    "tab.next",
    "page.prev",
    "page.next",
    "guide",
];

/// Returns `true` when `action` is a valid `caskade-input` wire action name.
pub fn is_valid_pad_action(action: &str) -> bool {
    ALLOWED_PAD_ACTIONS.contains(&action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_round_trip_as_single_json_lines() {
        let commands = [
            CompanionCommand::GetState,
            CompanionCommand::ListGames {
                offset: 0,
                limit: 50,
            },
            CompanionCommand::ToggleFavourite {
                game_id: "g-1".into(),
            },
            CompanionCommand::LaunchGame {
                game_id: "g-1".into(),
            },
            CompanionCommand::StopGame { game_id: None },
            CompanionCommand::SetConsoleMode { enabled: true },
            CompanionCommand::PadAction {
                action: "nav.up".into(),
            },
            CompanionCommand::OpenView {
                route: "/library".into(),
            },
            CompanionCommand::SyncNow,
            CompanionCommand::PowerAction {
                action: PowerAction::Sleep,
            },
            CompanionCommand::PowerAction {
                action: PowerAction::Reboot,
            },
            CompanionCommand::PowerAction {
                action: PowerAction::Shutdown,
            },
            CompanionCommand::RequestInstall {
                url: "https://example.invalid/game.zip".into(),
            },
            CompanionCommand::PairStream {
                code: "1234".into(),
            },
            CompanionCommand::UpdateGameNotes {
                game_id: "g-1".into(),
                notes: "Password: LARA".into(),
            },
        ];

        for command in commands {
            let line = serde_json::to_string(&command).unwrap();
            assert!(!line.contains('\n'));
            assert!(line.len() < MAX_COMMAND_BYTES);
            let parsed: CompanionCommand = serde_json::from_str(&line).unwrap();
            assert_eq!(parsed, command);
        }
    }

    #[test]
    fn events_use_camel_case_wire_shape() {
        let state = CompanionEvent::State(InstanceState {
            device_name: "Living room TV".into(),
            active_account: Some("Alex".into()),
            console_mode: true,
            running_game_id: Some("hades-ii".into()),
            running_game_title: Some("Hades II".into()),
            running_session_id: Some("sess-1".into()),
            wol_macs: vec!["AA:BB:CC:DD:EE:FF".into()],
            power_capabilities: PowerCapabilities {
                sleep: true,
                reboot: true,
                shutdown: true,
            },
            can_request_install: true,
            stream_host_id: Some("0123-host".into()),
            can_pair_stream: true,
            second_screen: Some(Box::new(SecondScreenState {
                game_id: "hades-ii".into(),
                title: "Hades II".into(),
                platform: Some("PC".into()),
                started_at_ms: Some(1_700_000_000_000),
                notes: "Check Erebus fountain".into(),
                controls: Some(SecondScreenControls {
                    layout: Some("generic".into()),
                    buttons: vec![SecondScreenButton {
                        button: "A".into(),
                        label: "Dash".into(),
                    }],
                    combos: vec![SecondScreenCombo {
                        sequence: "Hold X".into(),
                        description: "Omega Attack".into(),
                    }],
                }),
                active_cheats: vec!["Infinite Gold".into()],
                achievements: Some(SecondScreenAchievements {
                    unlocked: 3,
                    total: 40,
                    hardcore_unlocked: None,
                    recent: vec![SecondScreenAchievement {
                        id: "ach-1".into(),
                        title: "First Escape".into(),
                        description: "Escape once".into(),
                        unlocked: true,
                        hardcore: false,
                        unlocked_at_ms: Some(1_700_000_050_000),
                    }],
                }),
                manuals: vec![SecondScreenManual {
                    id: "man-1".into(),
                    title: "Reference Guide".into(),
                    page_count: Some(24),
                }],
            })),
        });
        let encoded = serde_json::to_string(&state).unwrap();
        assert!(encoded.contains(r#""type":"state""#), "{encoded}");
        assert!(
            encoded.contains(r#""deviceName":"Living room TV""#),
            "{encoded}"
        );
        assert!(encoded.contains(r#""consoleMode":true"#), "{encoded}");
        assert!(
            encoded.contains(r#""wolMacs":["AA:BB:CC:DD:EE:FF"]"#),
            "{encoded}"
        );
        assert!(
            encoded.contains(r#""powerCapabilities":{"sleep":true,"reboot":true,"shutdown":true}"#),
            "{encoded}"
        );
        assert!(encoded.contains(r#""canRequestInstall":true"#), "{encoded}");
        assert!(
            encoded.contains(r#""streamHostId":"0123-host""#),
            "{encoded}"
        );
        assert!(encoded.contains(r#""canPairStream":true"#), "{encoded}");
        let decoded: CompanionEvent = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, state);

        // Older state payloads without wolMacs or powerCapabilities still decode cleanly.
        let legacy = r#"{"type":"state","deviceName":"PC","consoleMode":false}"#;
        let parsed: CompanionEvent = serde_json::from_str(legacy).unwrap();
        assert_eq!(
            parsed,
            CompanionEvent::State(InstanceState {
                device_name: "PC".into(),
                active_account: None,
                console_mode: false,
                running_game_id: None,
                running_game_title: None,
                running_session_id: None,
                wol_macs: Vec::new(),
                power_capabilities: PowerCapabilities::default(),
                can_request_install: false,
                stream_host_id: None,
                can_pair_stream: false,
                second_screen: None,
            })
        );
    }

    #[test]
    fn stream_pairing_and_stream_apps_keep_the_wire_contract() {
        let command: CompanionCommand =
            serde_json::from_str(r#"{"type":"pairStream","code":"0420"}"#).unwrap();
        assert_eq!(
            command,
            CompanionCommand::PairStream {
                code: "0420".into()
            }
        );
        assert_eq!(
            serde_json::to_string(&command).unwrap(),
            r#"{"type":"pairStream","code":"0420"}"#
        );

        let mut game = CompanionGame {
            id: "g-1".into(),
            title: "Hades II".into(),
            platform: "PC".into(),
            source: String::new(),
            status: CompanionGameStatus::Installed,
            playtime_ms: 0,
            favorite: false,
            last_played_at_ms: None,
            release_date: None,
            genres: Vec::new(),
            description: String::new(),
            stream_app: Some("Hades II".into()),
        };
        let encoded = serde_json::to_string(&game).unwrap();
        assert!(encoded.contains(r#""streamApp":"Hades II""#), "{encoded}");
        assert_eq!(
            serde_json::from_str::<CompanionGame>(&encoded).unwrap(),
            game
        );

        // A game the host doesn't offer leaves the field out, and older
        // payloads without it decode.
        game.stream_app = None;
        let encoded = serde_json::to_string(&game).unwrap();
        assert!(!encoded.contains("streamApp"), "{encoded}");
        assert_eq!(
            serde_json::from_str::<CompanionGame>(&encoded).unwrap(),
            game
        );

        for code in [
            result_code::NOT_HOSTING,
            result_code::NO_PAIR_REQUEST,
            result_code::SEVERAL_PAIR_REQUESTS,
            result_code::INVALID_CODE,
        ] {
            let refused = CompanionEvent::refused(code, "no");
            let encoded = serde_json::to_string(&refused).unwrap();
            assert!(
                encoded.contains(&format!(r#""code":"{code}""#)),
                "{encoded}"
            );
        }
    }

    #[test]
    fn request_install_and_its_result_keep_the_wire_contract() {
        let command: CompanionCommand =
            serde_json::from_str(r#"{"type":"requestInstall","url":"magnet:?xt=urn:btih:00"}"#)
                .unwrap();
        assert_eq!(
            command,
            CompanionCommand::RequestInstall {
                url: "magnet:?xt=urn:btih:00".into()
            }
        );
        assert_eq!(
            serde_json::to_string(&command).unwrap(),
            r#"{"type":"requestInstall","url":"magnet:?xt=urn:btih:00"}"#
        );

        let queued = CompanionEvent::CommandResult {
            ok: true,
            message: None,
            code: None,
            request_id: Some("req-1".into()),
        };
        let encoded = serde_json::to_string(&queued).unwrap();
        assert_eq!(
            encoded,
            r#"{"type":"commandResult","ok":true,"requestId":"req-1"}"#
        );
        assert_eq!(
            serde_json::from_str::<CompanionEvent>(&encoded).unwrap(),
            queued
        );

        let refused = CompanionEvent::refused(result_code::INVALID_URL, "no");
        let encoded = serde_json::to_string(&refused).unwrap();
        assert_eq!(
            encoded,
            r#"{"type":"commandResult","ok":false,"message":"no","code":"invalidUrl"}"#
        );
        assert_eq!(
            serde_json::from_str::<CompanionEvent>(&encoded).unwrap(),
            refused
        );

        // Results from before codes and request ids still decode, and plain
        // results don't grow the new fields.
        for (legacy, expected) in [
            (
                r#"{"type":"commandResult","ok":true}"#,
                CompanionEvent::done(),
            ),
            (
                r#"{"type":"commandResult","ok":false,"message":"nope"}"#,
                CompanionEvent::failed("nope"),
            ),
        ] {
            let parsed: CompanionEvent = serde_json::from_str(legacy).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(serde_json::to_string(&parsed).unwrap(), legacy);
        }
    }

    #[test]
    fn route_and_pad_action_allowlists_reject_unknown_values() {
        assert_eq!(normalize_route("/home"), Some("/"));
        assert_eq!(normalize_route("/library"), Some("/library"));
        assert_eq!(normalize_route("/settings"), Some("/settings"));
        assert_eq!(normalize_route("javascript:alert(1)"), None);
        assert_eq!(normalize_route("/plugins/evil"), None);

        assert!(is_valid_pad_action("nav.up"));
        assert!(is_valid_pad_action("details"));
        assert!(is_valid_pad_action("guide"));
        assert!(!is_valid_pad_action("quick_look"));
        assert!(!is_valid_pad_action("exec"));
    }
}
