use super::super::Region;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::OnceLock};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscPart {
    pub number: u32,
    pub label: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedName {
    pub title: String,
    pub properties: Vec<String>,
    pub regions: Vec<String>,
    pub part: Option<DiscPart>,
}
/// No-Intro/Redump filename conventions, independent of platform detection.
pub fn parse_name(path: &Path, regions: &[Region]) -> ParsedName {
    static GROUPS: OnceLock<Regex> = OnceLock::new();
    static PART: OnceLock<Regex> = OnceLock::new();
    let groups = GROUPS.get_or_init(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]").unwrap());
    let part_re = PART.get_or_init(|| {
        Regex::new(r"(?i)^(disc|disk|side)\s*([0-9]+|[a-z])(?:\s*of\s*[0-9]+)?(?:\s|,|$)").unwrap()
    });
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let properties: Vec<_> = groups
        .find_iter(stem)
        .map(|m| m.as_str()[1..m.as_str().len() - 1].trim().to_string())
        .collect();
    let mut part = None;
    let mut found = Vec::new();
    for prop in &properties {
        if let Some(c) = part_re.captures(prop) {
            let value = &c[2];
            let number = value.parse::<u32>().ok().or_else(|| {
                value
                    .bytes()
                    .next()
                    .filter(|b| value.len() == 1 && b.is_ascii_alphabetic())
                    .map(|b| (b.to_ascii_uppercase() - b'A' + 1) as u32)
            });
            if let Some(number) = number.filter(|n| *n > 0) {
                let label = if c[1].eq_ignore_ascii_case("side") {
                    format!("Side {}", value.to_ascii_uppercase())
                } else {
                    format!("Disc {number}")
                };
                part = Some(DiscPart { number, label });
            }
        }
        for region in regions {
            if region.codes.iter().any(|code| {
                prop.eq_ignore_ascii_case(code)
                    || prop
                        .split([',', '+', '/'])
                        .any(|p| p.trim().eq_ignore_ascii_case(code))
            }) && !found.contains(&region.id)
            {
                found.push(region.id.clone());
            }
        }
    }
    let cleaned = groups
        .replace_all(stem, "")
        .replace('_', " ")
        .replace(['™', '®', '©'], "");
    let mut title = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let (main, subtitle) = title.split_once(" - ").unwrap_or((&title, ""));
    if main.to_lowercase().ends_with(", the") {
        title = format!(
            "The {}{}",
            main[..main.len() - 5].trim(),
            if subtitle.is_empty() {
                String::new()
            } else {
                format!(" - {subtitle}")
            }
        );
    }
    found.sort();
    ParsedName {
        title,
        properties,
        regions: found,
        part,
    }
}

/// Dump quality / category tags parsed from No-Intro, Redump, and GoodTools
/// bracketed properties (#217).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DumpFlags {
    pub prototype: bool,
    pub beta: bool,
    pub demo: bool,
    pub sample: bool,
    pub hack: bool,
    pub bad_dump: bool,
    pub unlicensed: bool,
    pub translation: bool,
}

impl DumpFlags {
    pub fn is_clean_release(&self) -> bool {
        !self.prototype && !self.beta && !self.demo && !self.sample && !self.hack && !self.bad_dump
    }
}

/// Smart import filter rules for a ROM scanner (#217).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RomFilterRules {
    pub exclude_prototypes: bool,
    pub exclude_betas: bool,
    pub exclude_demos: bool,
    pub exclude_hacks: bool,
    pub exclude_bad_dumps: bool,
    /// Ordered preference for picking a primary regional variant (e.g. `["usa", "europe", "japan"]`).
    pub preferred_regions: Vec<String>,
}

impl RomFilterRules {
    pub fn allows(&self, flags: &DumpFlags) -> bool {
        if self.exclude_prototypes && (flags.prototype || flags.sample) {
            return false;
        }
        if self.exclude_betas && flags.beta {
            return false;
        }
        if self.exclude_demos && flags.demo {
            return false;
        }
        if self.exclude_hacks && flags.hack {
            return false;
        }
        if self.exclude_bad_dumps && flags.bad_dump {
            return false;
        }
        true
    }
}

/// Extracts dump-quality flags from bracketed properties (#217).
pub fn parse_dump_flags(properties: &[String]) -> DumpFlags {
    let mut flags = DumpFlags::default();
    for raw in properties {
        let lower = raw.trim().to_ascii_lowercase();
        if lower == "proto" || lower.starts_with("proto ") || lower.contains("prototype") {
            flags.prototype = true;
        }
        if lower == "beta" || lower.starts_with("beta ") {
            flags.beta = true;
        }
        if lower == "demo" || lower.starts_with("demo ") || lower.contains("kiosk") {
            flags.demo = true;
        }
        if lower == "sample" || lower.starts_with("sample ") {
            flags.sample = true;
        }
        if lower == "unl" || lower == "unlicensed" || lower == "pirate" {
            flags.unlicensed = true;
        }
        if lower == "b"
            || lower.starts_with("b1")
            || lower.starts_with("b2")
            || lower.contains("bad dump")
        {
            flags.bad_dump = true;
        }
        if lower == "h"
            || lower.starts_with("h1")
            || lower.starts_with("h2")
            || lower.contains("hack")
            || lower.starts_with("t+")
            || lower.starts_with("t-")
        {
            if lower.starts_with("t+") || lower.starts_with("t-") {
                flags.translation = true;
            } else {
                flags.hack = true;
            }
        }
    }
    flags
}

/// Extracts a revision label such as `"Rev 1"` or `"v1.1"` from bracketed properties (#217).
pub fn parse_revision(properties: &[String]) -> Option<String> {
    for raw in properties {
        let trimmed = raw.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("rev ")
            || lower.starts_with("rev.")
            || (lower.starts_with('v') && lower.len() >= 2 && lower.as_bytes()[1].is_ascii_digit())
        {
            return Some(trimmed.to_owned());
        }
    }
    None
}

/// One concrete ROM file variant grouped under a game title (#217).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomVariant {
    pub path: String,
    pub format: String,
    pub regions: Vec<String>,
    pub revision: Option<String>,
    pub flags: DumpFlags,
}

/// Several regions, revisions, or formats representing the same game (#217).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomVariantGroup {
    pub title: String,
    pub primary_index: usize,
    pub variants: Vec<RomVariant>,
}

/// Filters `paths` with `rules` and groups regional/revision/format variants of
/// the same title together, selecting the preferred region as `primary_index` (#217).
pub fn group_rom_variants(
    paths: &[std::path::PathBuf],
    regions: &[Region],
    rules: &RomFilterRules,
) -> Vec<RomVariantGroup> {
    let mut by_key: std::collections::BTreeMap<String, (String, Vec<RomVariant>)> =
        std::collections::BTreeMap::new();
    for path in paths {
        let parsed = parse_name(path, regions);
        let flags = parse_dump_flags(&parsed.properties);
        if !rules.allows(&flags) {
            continue;
        }
        let revision = parse_revision(&parsed.properties);
        let format = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let key = parsed.title.to_ascii_lowercase();
        let entry = by_key
            .entry(key)
            .or_insert_with(|| (parsed.title.clone(), Vec::new()));
        entry.1.push(RomVariant {
            path: path.display().to_string(),
            format,
            regions: parsed.regions,
            revision,
            flags,
        });
    }

    by_key
        .into_values()
        .map(|(title, variants)| {
            let primary_index = pick_primary_variant(&variants, &rules.preferred_regions);
            RomVariantGroup {
                title,
                primary_index,
                variants,
            }
        })
        .collect()
}

fn pick_primary_variant(variants: &[RomVariant], preferred_regions: &[String]) -> usize {
    let mut best_idx = 0usize;
    let mut best_rank = (usize::MAX, 1usize, 0usize);
    for (idx, v) in variants.iter().enumerate() {
        let region_rank = preferred_regions
            .iter()
            .position(|pref| v.regions.iter().any(|r| r.eq_ignore_ascii_case(pref)))
            .unwrap_or(usize::MAX);
        let cleanliness = usize::from(!v.flags.is_clean_release());
        // Prefer modern compressed formats (chd/rvz) slightly over raw cue/iso when equal.
        let fmt_rank = match v.format.as_str() {
            "chd" | "rvz" => 0,
            _ => 1,
        };
        let rank = (region_rank, cleanliness, fmt_rank);
        if rank < best_rank {
            best_rank = rank;
            best_idx = idx;
        }
    }
    best_idx
}

#[cfg(test)]
mod variant_tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn filters_noisy_dumps_and_groups_regions_and_formats() {
        let regions = vec![
            Region {
                id: "usa".into(),
                name: "USA".into(),
                codes: vec!["USA".into()],
            },
            Region {
                id: "europe".into(),
                name: "Europe".into(),
                codes: vec!["Europe".into()],
            },
        ];
        let paths = vec![
            PathBuf::from("/roms/Super Mario World (Europe).sfc"),
            PathBuf::from("/roms/Super Mario World (USA) (Rev 1).sfc"),
            PathBuf::from("/roms/Super Mario World (USA) (Beta).sfc"),
            PathBuf::from("/roms/Super Mario World (USA) [b1].sfc"),
            PathBuf::from("/roms/Chrono Trigger (USA).chd"),
            PathBuf::from("/roms/Chrono Trigger (USA).cue"),
        ];
        let rules = RomFilterRules {
            exclude_prototypes: true,
            exclude_betas: true,
            exclude_demos: true,
            exclude_hacks: true,
            exclude_bad_dumps: true,
            preferred_regions: vec!["usa".into(), "europe".into()],
        };
        let groups = group_rom_variants(&paths, &regions, &rules);
        assert_eq!(groups.len(), 2);

        let smw = groups
            .iter()
            .find(|g| g.title == "Super Mario World")
            .unwrap();
        assert_eq!(smw.variants.len(), 2, "beta and bad dump excluded");
        assert_eq!(
            smw.variants[smw.primary_index].revision.as_deref(),
            Some("Rev 1")
        );
        assert_eq!(smw.variants[smw.primary_index].regions, vec!["usa"]);

        let ct = groups.iter().find(|g| g.title == "Chrono Trigger").unwrap();
        assert_eq!(ct.variants.len(), 2);
        assert_eq!(ct.variants[ct.primary_index].format, "chd");
    }
}
