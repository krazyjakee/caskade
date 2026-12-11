//! Controls at a glance (#215): per-game button labels, multi-button combos,
//! and console controller diagram metadata shared across the game page,
//! optional pre-launch card, and companion second screen (#226).

use serde::{Deserialize, Serialize};

/// Canonical controller diagram family shown for a platform.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PadLayout {
    Nes,
    Snes,
    N64,
    GameCube,
    Genesis,
    PlayStation,
    GameBoy,
    Arcade,
    #[default]
    Generic,
}

/// One physical button position on a controller diagram (normalised 0..100 SVG space).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagramButton {
    pub id: &'static str,
    pub label: &'static str,
    pub x: u16,
    pub y: u16,
}

impl PadLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nes => "nes",
            Self::Snes => "snes",
            Self::N64 => "n64",
            Self::GameCube => "gameCube",
            Self::Genesis => "genesis",
            Self::PlayStation => "playStation",
            Self::GameBoy => "gameBoy",
            Self::Arcade => "arcade",
            Self::Generic => "generic",
        }
    }

    /// Infers the best matching original controller diagram from a platform id or name.
    pub fn for_platform(platform: &str) -> Self {
        let p = platform.to_ascii_lowercase();
        if p.contains("genesis") || p.contains("mega drive") || p.contains("saturn") {
            Self::Genesis
        } else if p.contains("snes") || p.contains("super nintendo") || p.contains("super famicom")
        {
            Self::Snes
        } else if p.contains("nes") || p.contains("famicom") {
            Self::Nes
        } else if p.contains("n64") || p.contains("nintendo 64") {
            Self::N64
        } else if p.contains("gamecube") || p.contains("gcn") {
            Self::GameCube
        } else if p.contains("playstation")
            || p.contains("ps1")
            || p.contains("ps2")
            || p.contains("ps3")
            || p.contains("psp")
        {
            Self::PlayStation
        } else if p.contains("game boy")
            || p.contains("gba")
            || p.contains("gbc")
            || p.contains("gb")
        {
            Self::GameBoy
        } else if p.contains("arcade") || p.contains("mame") || p.contains("neogeo") {
            Self::Arcade
        } else {
            Self::Generic
        }
    }

    /// Standard labelled buttons for this controller family.
    pub fn buttons(self) -> &'static [DiagramButton] {
        match self {
            Self::Nes | Self::GameBoy => &[
                DiagramButton {
                    id: "dpad",
                    label: "D-Pad",
                    x: 22,
                    y: 52,
                },
                DiagramButton {
                    id: "select",
                    label: "Select",
                    x: 44,
                    y: 60,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 56,
                    y: 60,
                },
                DiagramButton {
                    id: "b",
                    label: "B",
                    x: 74,
                    y: 54,
                },
                DiagramButton {
                    id: "a",
                    label: "A",
                    x: 86,
                    y: 48,
                },
            ],
            Self::Snes => &[
                DiagramButton {
                    id: "l",
                    label: "L",
                    x: 22,
                    y: 18,
                },
                DiagramButton {
                    id: "r",
                    label: "R",
                    x: 78,
                    y: 18,
                },
                DiagramButton {
                    id: "dpad",
                    label: "D-Pad",
                    x: 22,
                    y: 52,
                },
                DiagramButton {
                    id: "select",
                    label: "Select",
                    x: 44,
                    y: 58,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 56,
                    y: 58,
                },
                DiagramButton {
                    id: "y",
                    label: "Y",
                    x: 72,
                    y: 52,
                },
                DiagramButton {
                    id: "x",
                    label: "X",
                    x: 79,
                    y: 40,
                },
                DiagramButton {
                    id: "b",
                    label: "B",
                    x: 79,
                    y: 64,
                },
                DiagramButton {
                    id: "a",
                    label: "A",
                    x: 86,
                    y: 52,
                },
            ],
            Self::N64 => &[
                DiagramButton {
                    id: "l",
                    label: "L",
                    x: 20,
                    y: 18,
                },
                DiagramButton {
                    id: "z",
                    label: "Z",
                    x: 50,
                    y: 78,
                },
                DiagramButton {
                    id: "r",
                    label: "R",
                    x: 80,
                    y: 18,
                },
                DiagramButton {
                    id: "stick",
                    label: "Stick",
                    x: 50,
                    y: 58,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 50,
                    y: 40,
                },
                DiagramButton {
                    id: "b",
                    label: "B",
                    x: 70,
                    y: 52,
                },
                DiagramButton {
                    id: "a",
                    label: "A",
                    x: 76,
                    y: 62,
                },
                DiagramButton {
                    id: "c",
                    label: "C-Buttons",
                    x: 82,
                    y: 38,
                },
            ],
            Self::Genesis => &[
                DiagramButton {
                    id: "dpad",
                    label: "D-Pad",
                    x: 22,
                    y: 52,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 48,
                    y: 44,
                },
                DiagramButton {
                    id: "x",
                    label: "X",
                    x: 68,
                    y: 38,
                },
                DiagramButton {
                    id: "y",
                    label: "Y",
                    x: 76,
                    y: 34,
                },
                DiagramButton {
                    id: "z",
                    label: "Z",
                    x: 84,
                    y: 30,
                },
                DiagramButton {
                    id: "a",
                    label: "A",
                    x: 68,
                    y: 58,
                },
                DiagramButton {
                    id: "b",
                    label: "B",
                    x: 76,
                    y: 54,
                },
                DiagramButton {
                    id: "c",
                    label: "C",
                    x: 84,
                    y: 50,
                },
            ],
            Self::PlayStation => &[
                DiagramButton {
                    id: "l1",
                    label: "L1",
                    x: 22,
                    y: 18,
                },
                DiagramButton {
                    id: "r1",
                    label: "R1",
                    x: 78,
                    y: 18,
                },
                DiagramButton {
                    id: "l2",
                    label: "L2",
                    x: 22,
                    y: 8,
                },
                DiagramButton {
                    id: "r2",
                    label: "R2",
                    x: 78,
                    y: 8,
                },
                DiagramButton {
                    id: "dpad",
                    label: "D-Pad",
                    x: 22,
                    y: 50,
                },
                DiagramButton {
                    id: "select",
                    label: "Select",
                    x: 44,
                    y: 50,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 56,
                    y: 50,
                },
                DiagramButton {
                    id: "square",
                    label: "Square",
                    x: 72,
                    y: 50,
                },
                DiagramButton {
                    id: "triangle",
                    label: "Triangle",
                    x: 79,
                    y: 38,
                },
                DiagramButton {
                    id: "cross",
                    label: "Cross",
                    x: 79,
                    y: 62,
                },
                DiagramButton {
                    id: "circle",
                    label: "Circle",
                    x: 86,
                    y: 50,
                },
            ],
            Self::Arcade => &[
                DiagramButton {
                    id: "stick",
                    label: "Stick",
                    x: 22,
                    y: 52,
                },
                DiagramButton {
                    id: "coin",
                    label: "Coin",
                    x: 42,
                    y: 24,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 54,
                    y: 24,
                },
                DiagramButton {
                    id: "btn1",
                    label: "Btn 1",
                    x: 64,
                    y: 44,
                },
                DiagramButton {
                    id: "btn2",
                    label: "Btn 2",
                    x: 74,
                    y: 40,
                },
                DiagramButton {
                    id: "btn3",
                    label: "Btn 3",
                    x: 84,
                    y: 44,
                },
                DiagramButton {
                    id: "btn4",
                    label: "Btn 4",
                    x: 64,
                    y: 64,
                },
                DiagramButton {
                    id: "btn5",
                    label: "Btn 5",
                    x: 74,
                    y: 60,
                },
                DiagramButton {
                    id: "btn6",
                    label: "Btn 6",
                    x: 84,
                    y: 64,
                },
            ],
            Self::GameCube | Self::Generic => &[
                DiagramButton {
                    id: "lb",
                    label: "LB",
                    x: 22,
                    y: 18,
                },
                DiagramButton {
                    id: "rb",
                    label: "RB",
                    x: 78,
                    y: 18,
                },
                DiagramButton {
                    id: "lt",
                    label: "LT",
                    x: 22,
                    y: 8,
                },
                DiagramButton {
                    id: "rt",
                    label: "RT",
                    x: 78,
                    y: 8,
                },
                DiagramButton {
                    id: "dpad",
                    label: "D-Pad",
                    x: 22,
                    y: 52,
                },
                DiagramButton {
                    id: "select",
                    label: "Select",
                    x: 44,
                    y: 52,
                },
                DiagramButton {
                    id: "start",
                    label: "Start",
                    x: 56,
                    y: 52,
                },
                DiagramButton {
                    id: "x",
                    label: "X",
                    x: 72,
                    y: 52,
                },
                DiagramButton {
                    id: "y",
                    label: "Y",
                    x: 79,
                    y: 40,
                },
                DiagramButton {
                    id: "a",
                    label: "A",
                    x: 79,
                    y: 64,
                },
                DiagramButton {
                    id: "b",
                    label: "B",
                    x: 86,
                    y: 52,
                },
            ],
        }
    }
}

/// One annotated button action for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlBinding {
    pub button: String,
    pub label: String,
}

/// One multi-button move or sequential combo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlCombo {
    pub sequence: String,
    pub description: String,
}

/// Portable per-game controls card persisted in `game_controls`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameControls {
    pub layout: PadLayout,
    pub buttons: Vec<ControlBinding>,
    pub combos: Vec<ControlCombo>,
}

impl GameControls {
    pub fn is_empty(&self) -> bool {
        self.buttons.iter().all(|b| b.label.trim().is_empty()) && self.combos.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_platform_names_to_original_pad_layouts() {
        assert_eq!(PadLayout::for_platform("nintendo_snes"), PadLayout::Snes);
        assert_eq!(PadLayout::for_platform("Nintendo 64"), PadLayout::N64);
        assert_eq!(PadLayout::for_platform("Sega Genesis"), PadLayout::Genesis);
        assert_eq!(
            PadLayout::for_platform("PlayStation 2"),
            PadLayout::PlayStation
        );
        assert_eq!(PadLayout::for_platform("Arcade"), PadLayout::Arcade);
        assert!(!PadLayout::Snes.buttons().is_empty());
    }
}
