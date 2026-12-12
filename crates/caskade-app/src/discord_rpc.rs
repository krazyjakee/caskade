//! Opt-in local Discord Rich Presence IPC client (#229).
//!
//! Communicates strictly with a local Discord client socket (`discord-ipc-0..9`)
//! only when enabled, with zero background polling and silent degradation when
//! Discord is absent. Respects privacy toggles for hidden games, platform label,
//! and elapsed timer.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Discord IPC frame opcodes.
pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;

/// User-configurable privacy options for Discord Rich Presence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordPrivacy {
    pub enabled: bool,
    pub suppress_hidden_games: bool,
    pub show_platform: bool,
    pub show_elapsed_time: bool,
}

impl Default for DiscordPrivacy {
    fn default() -> Self {
        Self {
            enabled: false,
            suppress_hidden_games: true,
            show_platform: true,
            show_elapsed_time: true,
        }
    }
}

/// Game activity snapshot sent to Discord Rich Presence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceActivity {
    pub game_title: String,
    pub platform: Option<String>,
    pub started_at_secs: Option<i64>,
    pub hidden: bool,
}

/// Encodes one Discord IPC binary frame: `[opcode: u32 LE][len: u32 LE][utf8 json]`.
pub fn encode_ipc_frame(opcode: u32, payload: &Value) -> Vec<u8> {
    let body = payload.to_string();
    let bytes = body.as_bytes();
    let mut frame = Vec::with_capacity(8 + bytes.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    frame.extend_from_slice(bytes);
    frame
}

/// Decodes one Discord IPC binary frame from `reader`.
pub fn decode_ipc_frame<R: Read>(reader: &mut R) -> std::io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 256 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Discord IPC frame too large",
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let value: Value = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok((opcode, value))
}

/// Builds a `SET_ACTIVITY` JSON payload honoring `privacy`, or `None` when
/// presence should be suppressed (disabled or hidden game).
pub fn build_set_activity(
    pid: u32,
    nonce: &str,
    activity: Option<&PresenceActivity>,
    privacy: &DiscordPrivacy,
) -> Option<Value> {
    if !privacy.enabled {
        return None;
    }
    let activity_json = match activity {
        None => Value::Null,
        Some(act) if act.hidden && privacy.suppress_hidden_games => Value::Null,
        Some(act) => {
            let mut obj = serde_json::Map::new();
            obj.insert("details".into(), json!(act.game_title));
            if privacy.show_platform
                && let Some(ref platform) = act.platform
                && !platform.trim().is_empty()
            {
                obj.insert("state".into(), json!(format!("Playing on {platform}")));
            }
            if privacy.show_elapsed_time
                && let Some(start) = act.started_at_secs
            {
                obj.insert("timestamps".into(), json!({ "start": start }));
            }
            Value::Object(obj)
        }
    };
    Some(json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": activity_json
        },
        "nonce": nonce
    }))
}

/// Sends a Discord handshake + `SET_ACTIVITY` frame over any `Read + Write`
/// transport (Unix domain socket, Windows named pipe, or test mock stream).
pub fn send_activity_over_stream<S: Read + Write>(
    stream: &mut S,
    client_id: &str,
    pid: u32,
    nonce: &str,
    activity: Option<&PresenceActivity>,
    privacy: &DiscordPrivacy,
) -> std::io::Result<bool> {
    let Some(payload) = build_set_activity(pid, nonce, activity, privacy) else {
        return Ok(false);
    };
    let handshake = encode_ipc_frame(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id }));
    stream.write_all(&handshake)?;
    let _ = decode_ipc_frame(stream)?;
    let frame = encode_ipc_frame(OP_FRAME, &payload);
    stream.write_all(&frame)?;
    stream.flush()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn encodes_decodes_and_respects_privacy_suppression() {
        let mut privacy = DiscordPrivacy::default();
        let act = PresenceActivity {
            game_title: "Celeste".into(),
            platform: Some("PC".into()),
            started_at_secs: Some(1_700_000_000),
            hidden: false,
        };
        // Off by default.
        assert!(build_set_activity(1234, "n1", Some(&act), &privacy).is_none());

        privacy.enabled = true;
        let payload = build_set_activity(1234, "n1", Some(&act), &privacy).unwrap();
        assert_eq!(payload["args"]["activity"]["details"], "Celeste");
        assert_eq!(payload["args"]["activity"]["state"], "Playing on PC");
        assert_eq!(
            payload["args"]["activity"]["timestamps"]["start"],
            1_700_000_000
        );

        // Hidden game is cleared when suppress_hidden_games is true.
        let hidden = PresenceActivity {
            hidden: true,
            ..act.clone()
        };
        let cleared = build_set_activity(1234, "n2", Some(&hidden), &privacy).unwrap();
        assert!(cleared["args"]["activity"].is_null());

        // Frame round-trip.
        let bytes = encode_ipc_frame(OP_FRAME, &payload);
        let mut cur = Cursor::new(bytes);
        let (op, decoded) = decode_ipc_frame(&mut cur).unwrap();
        assert_eq!(op, OP_FRAME);
        assert_eq!(decoded, payload);
    }
}
