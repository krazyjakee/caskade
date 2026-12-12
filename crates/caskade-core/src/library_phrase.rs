//! Lightweight local phrase parser for Library search (#221).
//!
//! Recognises natural phrases such as `"Konami on NES"`, `"racing 90s"`, or
//! `"installed rpg"` entirely offline without adding a heavy multi-facet filter
//! builder UI. Pressing Enter still runs literal text search; Tab or clicking
//! the *"Understood as…"* chip applies the structured interpretation.

use serde::{Deserialize, Serialize};

use crate::model::GameFilter;

/// Structured narrowing parsed from a user's search phrase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSearchPhrase {
    /// Original query string.
    pub raw: String,
    /// Matched library filter (`installed`, `favourites`, `emulated`, `web`, `owned`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<GameFilter>,
    /// Matched platform name as stored in the library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Matched genre name as stored in the library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// Inclusive release year lower bound (e.g. `1990` for `"90s"` or `"1994"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_from: Option<u32>,
    /// Inclusive release year upper bound (e.g. `1999` for `"90s"` or `"1994"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_to: Option<u32>,
    /// Remaining free-text search terms (studio, title words, tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Human-readable summary shown in the *"Understood as…"* chip.
    pub summary: String,
}

impl ParsedSearchPhrase {
    /// Whether at least one structured facet was extracted beyond plain text.
    pub fn has_facets(&self) -> bool {
        self.filter.is_some()
            || self.platform.is_some()
            || self.genre.is_some()
            || self.year_from.is_some()
    }
}

/// Built-in common platform aliases mapping lowercase shorthand to canonical names
/// searched against the library's actual platform list.
const PLATFORM_ALIASES: &[(&str, &[&str])] = &[
    ("nes", &["nes", "nintendo entertainment system", "famicom"]),
    (
        "snes",
        &[
            "snes",
            "super nintendo",
            "super nintendo entertainment system",
            "super famicom",
        ],
    ),
    ("n64", &["n64", "nintendo 64"]),
    ("gamecube", &["gamecube", "gcn", "ngc"]),
    ("wii", &["wii", "nintendo wii"]),
    ("switch", &["switch", "nintendo switch"]),
    ("gb", &["gb", "game boy"]),
    ("gbc", &["gbc", "game boy color"]),
    ("gba", &["gba", "game boy advance"]),
    ("nds", &["nds", "ds", "nintendo ds"]),
    ("3ds", &["3ds", "nintendo 3ds"]),
    ("ps1", &["ps1", "psx", "playstation"]),
    ("ps2", &["ps2", "playstation 2"]),
    ("ps3", &["ps3", "playstation 3"]),
    ("psp", &["psp", "playstation portable"]),
    (
        "genesis",
        &["genesis", "mega drive", "sega genesis", "sega mega drive"],
    ),
    ("dreamcast", &["dreamcast", "sega dreamcast"]),
    ("saturn", &["saturn", "sega saturn"]),
    ("arcade", &["arcade", "mame"]),
    ("pc", &["pc", "windows", "linux", "macos"]),
];

const BUILTIN_GENRES: &[&str] = &[
    "action",
    "adventure",
    "arcade",
    "fighting",
    "horror",
    "indie",
    "platform",
    "platformer",
    "puzzle",
    "racing",
    "role-playing",
    "rpg",
    "shooter",
    "simulation",
    "sport",
    "sports",
    "strategy",
    "tactical",
];

/// Parses `query` against the platforms and genres currently present in the
/// user's library. Returns `None` when the query is plain text with no
/// recognised structured facets.
pub fn parse_search_phrase(
    query: &str,
    known_platforms: &[String],
    known_genres: &[String],
) -> Option<ParsedSearchPhrase> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let mut used = vec![false; tokens.len()];
    let mut filter: Option<GameFilter> = None;
    let mut platform: Option<String> = None;
    let mut genre: Option<String> = None;
    let mut year_from: Option<u32> = None;
    let mut year_to: Option<u32> = None;

    // 1. Check for explicit `"on <platform>"` (1 or 2 words after `on`).
    for i in 0..tokens.len() {
        if tokens[i].eq_ignore_ascii_case("on") && i + 1 < tokens.len() && platform.is_none() {
            if i + 2 < tokens.len() {
                let two = format!("{} {}", tokens[i + 1], tokens[i + 2]);
                if let Some(matched) = match_platform(&two, known_platforms) {
                    platform = Some(matched);
                    used[i] = true;
                    used[i + 1] = true;
                    used[i + 2] = true;
                    continue;
                }
            }
            if let Some(matched) = match_platform(tokens[i + 1], known_platforms) {
                platform = Some(matched);
                used[i] = true;
                used[i + 1] = true;
            }
        }
    }

    // 2. Scan remaining single tokens for status filters, decades/years, platforms, genres.
    for i in 0..tokens.len() {
        if used[i] {
            continue;
        }
        let lower = tokens[i]
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
            .to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }

        if filter.is_none()
            && let Some(f) = match_filter(&lower)
        {
            filter = Some(f);
            used[i] = true;
            continue;
        }

        if year_from.is_none()
            && let Some((from, to)) = match_year_or_decade(&lower)
        {
            year_from = Some(from);
            year_to = Some(to);
            used[i] = true;
            continue;
        }

        if platform.is_none()
            && tokens.len() > 1
            && let Some(matched) = match_platform(&lower, known_platforms)
        {
            platform = Some(matched);
            used[i] = true;
            continue;
        }

        if genre.is_none()
            && let Some(matched) = match_genre(&lower, known_genres)
        {
            genre = Some(matched);
            used[i] = true;
            continue;
        }
    }

    // Drop trailing/leading connector words (`in`, `from`, `for`, `games`) only
    // when at least one facet was matched.
    let mut leftover: Vec<&str> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if used[i] {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if matches!(lower.as_str(), "games" | "game" | "in" | "from" | "on") {
            continue;
        }
        leftover.push(*token);
    }

    let text = if leftover.is_empty() {
        None
    } else {
        Some(leftover.join(" "))
    };

    let mut summary_parts: Vec<String> = Vec::new();
    if let Some(f) = filter {
        summary_parts.push(filter_label(f).to_owned());
    }
    if let Some(ref g) = genre {
        summary_parts.push(g.clone());
    }
    if let Some(ref p) = platform {
        summary_parts.push(format!("on {p}"));
    }
    if let (Some(from), Some(to)) = (year_from, year_to) {
        if from == to {
            summary_parts.push(from.to_string());
        } else {
            summary_parts.push(format!("{from}–{to}"));
        }
    }
    if let Some(ref t) = text {
        summary_parts.push(format!("“{t}”"));
    }

    let parsed = ParsedSearchPhrase {
        raw: trimmed.to_owned(),
        filter,
        platform,
        genre,
        year_from,
        year_to,
        text,
        summary: summary_parts.join(" · "),
    };
    parsed.has_facets().then_some(parsed)
}

/// Generates up to three helpful example phrases tailored to the platforms and
/// genres present in the user's library.
pub fn sample_search_phrases(known_platforms: &[String], known_genres: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(platform) = known_platforms.first() {
        if let Some(genre) = known_genres.first() {
            out.push(format!("{genre} on {platform}"));
        } else {
            out.push(format!("installed on {platform}"));
        }
    }
    if let Some(genre) = known_genres.get(1).or_else(|| known_genres.first()) {
        out.push(format!("{genre} 90s"));
    }
    out.push("favourites".to_owned());
    out.truncate(3);
    out
}

fn match_filter(lower: &str) -> Option<GameFilter> {
    match lower {
        "installed" => Some(GameFilter::Installed),
        "favorite" | "favorites" | "favourite" | "favourites" | "starred" => {
            Some(GameFilter::Favorites)
        }
        "emulated" | "retro" | "roms" => Some(GameFilter::Emulated),
        "web" | "browser" => Some(GameFilter::Web),
        "owned" | "uninstalled" => Some(GameFilter::Owned),
        "recent" | "played" => Some(GameFilter::Recent),
        _ => None,
    }
}

fn filter_label(filter: GameFilter) -> &'static str {
    match filter {
        GameFilter::All => "All games",
        GameFilter::Installed => "Installed",
        GameFilter::Favorites => "Favourites",
        GameFilter::Recent => "Recently played",
        GameFilter::Emulated => "Emulated",
        GameFilter::Web => "Web",
        GameFilter::Owned => "Ready to install",
    }
}

fn match_year_or_decade(lower: &str) -> Option<(u32, u32)> {
    // Decades: `80s`, `90s`, `1980s`, `1990s`, `2000s`, `2010s`, `2020s`
    if let Some(prefix) = lower.strip_suffix('s') {
        if prefix.len() == 2
            && let Ok(short) = prefix.parse::<u32>()
            && short % 10 == 0
        {
            let base = if short >= 70 {
                1900 + short
            } else {
                2000 + short
            };
            return Some((base, base + 9));
        }
        if prefix.len() == 4
            && let Ok(full) = prefix.parse::<u32>()
            && (1970..=2030).contains(&full)
            && full % 10 == 0
        {
            return Some((full, full + 9));
        }
    }
    // Exact year: 1970..=2035
    if lower.len() == 4
        && let Ok(year) = lower.parse::<u32>()
        && (1970..=2035).contains(&year)
    {
        return Some((year, year));
    }
    None
}

fn match_platform(token: &str, known_platforms: &[String]) -> Option<String> {
    let lower = token.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    // Direct case-insensitive match against the library's own platforms first.
    if let Some(exact) = known_platforms
        .iter()
        .find(|p| p.to_ascii_lowercase() == lower)
    {
        return Some(exact.clone());
    }
    // Alias match against library platforms, falling back to canonical alias.
    for (_, aliases) in PLATFORM_ALIASES {
        if aliases.iter().any(|alias| *alias == lower) {
            for p in known_platforms {
                let pl = p.to_ascii_lowercase();
                if aliases
                    .iter()
                    .any(|alias| pl == *alias || pl.contains(alias))
                {
                    return Some(p.clone());
                }
            }
            return None;
        }
    }
    None
}

fn match_genre(lower: &str, known_genres: &[String]) -> Option<String> {
    if let Some(exact) = known_genres
        .iter()
        .find(|g| g.to_ascii_lowercase() == lower)
    {
        return Some(exact.clone());
    }
    if BUILTIN_GENRES.contains(&lower) {
        if let Some(partial) = known_genres
            .iter()
            .find(|g| g.to_ascii_lowercase().contains(lower))
        {
            return Some(partial.clone());
        }
        // Only return a built-in genre when the user's library has no genre list supplied.
        if known_genres.is_empty() {
            let mut chars = lower.chars();
            if let Some(first) = chars.next() {
                return Some(format!("{}{}", first.to_uppercase(), chars.as_str()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_studio_platform_decade_and_status_phrases() {
        let platforms = vec!["NES".into(), "Super Nintendo".into(), "PC".into()];
        let genres = vec![
            "Racing".into(),
            "Role-playing (RPG)".into(),
            "Shooter".into(),
        ];

        let p1 = parse_search_phrase("Konami on NES", &platforms, &genres).unwrap();
        assert_eq!(p1.platform.as_deref(), Some("NES"));
        assert_eq!(p1.text.as_deref(), Some("Konami"));
        assert!(p1.summary.contains("on NES"));

        let p2 = parse_search_phrase("racing 90s", &platforms, &genres).unwrap();
        assert_eq!(p2.genre.as_deref(), Some("Racing"));
        assert_eq!(p2.year_from, Some(1990));
        assert_eq!(p2.year_to, Some(1999));
        assert_eq!(p2.text, None);

        let p3 = parse_search_phrase("installed rpg on snes", &platforms, &genres).unwrap();
        assert_eq!(p3.filter, Some(GameFilter::Installed));
        assert_eq!(p3.platform.as_deref(), Some("Super Nintendo"));
        assert_eq!(p3.genre.as_deref(), Some("Role-playing (RPG)"));

        // Plain title with no structured facets returns None.
        assert!(parse_search_phrase("Chrono Trigger", &platforms, &genres).is_none());
    }

    #[test]
    fn generates_sample_phrases_from_library_values() {
        let samples = sample_search_phrases(&["SNES".into()], &["RPG".into(), "Racing".into()]);
        assert_eq!(samples, vec!["RPG on SNES", "Racing 90s", "favourites"]);
    }
}
