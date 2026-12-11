//! Offline DAT verification (No-Intro, Redump, MAME) (#218).
//!
//! Streams `.dat` files line-by-line and hashes ROM files in fixed 64 KiB
//! chunks so huge disc images or large MAME DATs never load whole into memory.
//! Strictly read-only: never renames, moves, or deletes ROM files.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use md5::Digest as _;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// One ROM hash entry read from a `.dat` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatRomEntry {
    pub game_name: String,
    pub rom_name: String,
    pub size: Option<u64>,
    pub crc32: Option<String>,
    pub md5: Option<String>,
    pub sha1: Option<String>,
}

/// Parsed `.dat` catalog header and indexed entries.
#[derive(Debug, Clone, Default)]
pub struct DatCatalog {
    pub name: String,
    pub roms: Vec<DatRomEntry>,
}

/// Computed hashes for one local ROM file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomHashes {
    pub size: u64,
    pub crc32: String,
    pub md5: String,
    pub sha1: String,
}

/// Verification outcome for one local ROM file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedRomFile {
    pub file_name: String,
    pub path: String,
    pub matched_game: Option<String>,
    pub matched_rom: Option<String>,
    pub sha1: String,
    pub crc32: String,
    pub verified: bool,
}

/// Full read-only verification report for a platform against a `.dat` file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatVerificationReport {
    pub platform_id: String,
    pub dat_name: String,
    pub dat_path: String,
    /// Total ROM dumps listed in the DAT ("Every dump").
    pub total_dumps: u32,
    /// Total distinct base game titles in the DAT ("One version per game").
    pub total_games: u32,
    pub matched_dumps: u32,
    pub matched_games: u32,
    pub verified_files: Vec<VerifiedRomFile>,
    pub unverified_files: Vec<VerifiedRomFile>,
    /// Sample/list of DAT game names not present in the local ROM set.
    pub missing_games: Vec<String>,
    pub verified_at_ms: i64,
}

/// Standard IEEE 802.3 CRC-32 accumulator (zero external crate dependency).
struct Crc32(u32);

impl Crc32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut j = 0;
            while j < 8 {
                if crc & 1 != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
                j += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };

    fn new() -> Self {
        Self(0xFFFF_FFFF)
    }

    fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            let idx = ((self.0 ^ (b as u32)) & 0xFF) as usize;
            self.0 = (self.0 >> 8) ^ Self::TABLE[idx];
        }
    }

    fn finalize(self) -> u32 {
        !self.0
    }
}

/// Streams `path` in 64 KiB chunks to compute CRC32, MD5, and SHA1 without
/// loading large ROMs/ISOs whole into memory.
pub fn hash_rom_file(path: &Path) -> Result<RomHashes> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut buf = [0u8; 64 * 1024];
    let mut crc = Crc32::new();
    let mut md5 = md5::Md5::new();
    let mut sha1 = sha1::Sha1::new();
    let mut size = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let slice = &buf[..n];
        size = size.saturating_add(n as u64);
        crc.update(slice);
        md5.update(slice);
        sha1.update(slice);
    }
    Ok(RomHashes {
        size,
        crc32: format!("{:08x}", crc.finalize()),
        md5: to_hex(&md5.finalize()),
        sha1: to_hex(&sha1.finalize()),
    })
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Parses a No-Intro / Redump / MAME XML `.dat` file in a streaming pass.
pub fn parse_dat_file(path: &Path) -> Result<DatCatalog> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut catalog = DatCatalog {
        name: path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("DAT")
            .to_owned(),
        roms: Vec::new(),
    };
    let mut in_header = false;
    let mut current_game: Option<String> = None;

    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.contains("<header") {
            in_header = true;
        }
        if in_header {
            if let Some(name) = extract_tag_text(trimmed, "name") {
                catalog.name = unescape_xml(&name);
            }
            if trimmed.contains("</header>") {
                in_header = false;
            }
            continue;
        }
        if trimmed.starts_with("<game ") || trimmed.starts_with("<machine ") {
            if let Some(name) = extract_attr(trimmed, "name") {
                current_game = Some(unescape_xml(&name));
            }
            continue;
        }
        if trimmed.starts_with("</game>") || trimmed.starts_with("</machine>") {
            current_game = None;
            continue;
        }
        if trimmed.starts_with("<rom ")
            && let Some(ref game_name) = current_game
        {
            let rom_name = extract_attr(trimmed, "name")
                .map(|s| unescape_xml(&s))
                .unwrap_or_default();
            let size = extract_attr(trimmed, "size").and_then(|s| s.parse::<u64>().ok());
            let crc32 = extract_attr(trimmed, "crc").map(|s| s.to_ascii_lowercase());
            let md5 = extract_attr(trimmed, "md5").map(|s| s.to_ascii_lowercase());
            let sha1 = extract_attr(trimmed, "sha1").map(|s| s.to_ascii_lowercase());
            if crc32.is_some() || md5.is_some() || sha1.is_some() {
                catalog.roms.push(DatRomEntry {
                    game_name: game_name.clone(),
                    rom_name,
                    size,
                    crc32,
                    md5,
                    sha1,
                });
            }
        }
    }

    if catalog.roms.is_empty() {
        return Err(Error::Invalid(crate::tr!(
            "No ROM hash entries were found in that DAT file."
        )));
    }
    Ok(catalog)
}

fn extract_tag_text(line: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = line.find(&open)? + open.len();
    let end = line[start..].find(&close)? + start;
    Some(line[start..end].trim().to_owned())
}

fn extract_attr(line: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = line.find(&needle)? + needle.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_owned())
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Normalises a DAT game title to its base game name (stripping `(Region)` /
/// `(Rev X)` parenthetical tags) for "One version per game" counting.
fn base_game_title(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut depth = 0u32;
    for ch in name.chars() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Verifies `rom_paths` against `dat_path` without modifying any ROM file.
pub fn verify_platform_with_dat(
    platform_id: &str,
    dat_path: &Path,
    rom_paths: &[PathBuf],
    cancelled: Option<&Arc<AtomicBool>>,
) -> Result<DatVerificationReport> {
    let catalog = parse_dat_file(dat_path)?;
    let mut by_sha1: HashMap<&str, usize> = HashMap::new();
    let mut by_md5: HashMap<&str, usize> = HashMap::new();
    let mut by_crc: HashMap<&str, usize> = HashMap::new();
    let mut all_base_games: HashMap<String, String> = HashMap::new();

    for (idx, entry) in catalog.roms.iter().enumerate() {
        if let Some(ref h) = entry.sha1 {
            by_sha1.insert(h.as_str(), idx);
        }
        if let Some(ref h) = entry.md5 {
            by_md5.insert(h.as_str(), idx);
        }
        if let Some(ref h) = entry.crc32 {
            by_crc.insert(h.as_str(), idx);
        }
        let base = base_game_title(&entry.game_name);
        all_base_games
            .entry(base)
            .or_insert_with(|| entry.game_name.clone());
    }

    let mut matched_dump_indices: HashSet<usize> = HashSet::new();
    let mut matched_base_games: HashSet<String> = HashSet::new();
    let mut verified_files = Vec::new();
    let mut unverified_files = Vec::new();

    for path in rom_paths {
        if cancelled.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(Error::Invalid(crate::tr!(
                "DAT verification was cancelled."
            )));
        }
        let Ok(hashes) = hash_rom_file(path) else {
            continue;
        };
        let found_idx = by_sha1
            .get(hashes.sha1.as_str())
            .or_else(|| by_md5.get(hashes.md5.as_str()))
            .or_else(|| by_crc.get(hashes.crc32.as_str()))
            .copied();

        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();

        if let Some(idx) = found_idx {
            let entry = &catalog.roms[idx];
            matched_dump_indices.insert(idx);
            matched_base_games.insert(base_game_title(&entry.game_name));
            verified_files.push(VerifiedRomFile {
                file_name,
                path: path.display().to_string(),
                matched_game: Some(entry.game_name.clone()),
                matched_rom: Some(entry.rom_name.clone()),
                sha1: hashes.sha1,
                crc32: hashes.crc32,
                verified: true,
            });
        } else {
            unverified_files.push(VerifiedRomFile {
                file_name,
                path: path.display().to_string(),
                matched_game: None,
                matched_rom: None,
                sha1: hashes.sha1,
                crc32: hashes.crc32,
                verified: false,
            });
        }
    }

    let mut missing_games: Vec<String> = all_base_games
        .into_iter()
        .filter(|(base, _)| !matched_base_games.contains(base))
        .map(|(_, display)| display)
        .collect();
    missing_games.sort();
    let total_games = (matched_base_games.len() + missing_games.len()) as u32;
    // Keep missing list bounded for compact UI/SQLite display.
    missing_games.truncate(500);

    Ok(DatVerificationReport {
        platform_id: platform_id.to_owned(),
        dat_name: catalog.name,
        dat_path: dat_path.display().to_string(),
        total_dumps: catalog.roms.len() as u32,
        total_games,
        matched_dumps: matched_dump_indices.len() as u32,
        matched_games: matched_base_games.len() as u32,
        verified_files,
        unverified_files,
        missing_games,
        verified_at_ms: crate::now_ms(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_roms_against_no_intro_xml_dat_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let good_rom = dir.path().join("Super Mario World (USA).sfc");
        let bad_rom = dir.path().join("Unknown Hack.sfc");
        std::fs::write(&good_rom, b"SMW-GOOD-DUMP-BYTES").unwrap();
        std::fs::write(&bad_rom, b"RANDOM-MODIFIED-BYTES").unwrap();

        let good_hashes = hash_rom_file(&good_rom).unwrap();
        let dat_path = dir.path().join("snes.dat");
        let dat_xml = format!(
            r#"<?xml version="1.0"?>
<datafile>
  <header>
    <name>Nintendo - Super Nintendo Entertainment System</name>
  </header>
  <game name="Super Mario World (USA)">
    <rom name="Super Mario World (USA).sfc" size="{size}" crc="{crc}" md5="{md5}" sha1="{sha1}"/>
  </game>
  <game name="Super Mario World (Europe)">
    <rom name="Super Mario World (Europe).sfc" size="10" crc="11111111" md5="11111111111111111111111111111111" sha1="1111111111111111111111111111111111111111"/>
  </game>
  <game name="Chrono Trigger (USA)">
    <rom name="Chrono Trigger (USA).sfc" size="10" crc="22222222" md5="22222222222222222222222222222222" sha1="2222222222222222222222222222222222222222"/>
  </game>
</datafile>"#,
            size = good_hashes.size,
            crc = good_hashes.crc32,
            md5 = good_hashes.md5,
            sha1 = good_hashes.sha1,
        );
        std::fs::write(&dat_path, dat_xml).unwrap();

        let report = verify_platform_with_dat(
            "nintendo_snes",
            &dat_path,
            &[good_rom.clone(), bad_rom],
            None,
        )
        .unwrap();
        assert_eq!(
            report.dat_name,
            "Nintendo - Super Nintendo Entertainment System"
        );
        assert_eq!(report.total_dumps, 3);
        assert_eq!(report.total_games, 2); // SMW (USA+Europe collapse to 1 base game) + Chrono Trigger
        assert_eq!(report.matched_dumps, 1);
        assert_eq!(report.matched_games, 1);
        assert_eq!(report.verified_files.len(), 1);
        assert_eq!(report.unverified_files.len(), 1);
        assert_eq!(report.missing_games, vec!["Chrono Trigger (USA)"]);
        // Read-only guarantee: original file bytes unchanged.
        assert_eq!(std::fs::read(&good_rom).unwrap(), b"SMW-GOOD-DUMP-BYTES");
    }
}
