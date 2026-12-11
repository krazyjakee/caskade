//! Orphan artwork and media cache cleanup (#219): finds content-addressed
//! directories in `<cache>/artwork/` no longer referenced by any DB row,
//! guards against racing active downloads, and deletes only on confirmation.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::db::LibraryStore;

/// Default recency safety window: files modified within the last 5 minutes are
/// never flagged or deleted so active imports/downloads cannot race cleanup.
pub const DEFAULT_MIN_AGE_SECS: u64 = 300;

/// One unreferenced artwork hash directory found in the cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanMediaEntry {
    pub hash: String,
    pub bytes: u64,
    pub modified_ms: i64,
}

/// Preview report returned before any file is deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanMediaReport {
    pub entries: Vec<OrphanMediaEntry>,
    pub total_bytes: u64,
    pub skipped_recent: u32,
}

/// Result of deleting confirmed orphan entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanCleanupOutcome {
    pub deleted_count: u32,
    pub freed_bytes: u64,
    pub skipped_count: u32,
}

fn is_sha256_hex(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn dir_size_and_mtime(path: &Path) -> (u64, Option<SystemTime>) {
    let mut total = 0u64;
    let mut newest = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(meta) = entry.metadata() {
                if let Ok(m) = meta.modified() {
                    newest = Some(match newest {
                        Some(cur) if cur > m => cur,
                        _ => m,
                    });
                }
                if meta.is_file() {
                    total = total.saturating_add(meta.len());
                } else if meta.is_dir() {
                    let (sub_bytes, sub_mtime) = dir_size_and_mtime(&p);
                    total = total.saturating_add(sub_bytes);
                    if let Some(m) = sub_mtime {
                        newest = Some(match newest {
                            Some(cur) if cur > m => cur,
                            _ => m,
                        });
                    }
                }
            }
        }
    }
    (total, newest)
}

fn is_too_recent(modified: Option<SystemTime>, now: SystemTime, min_age: Duration) -> bool {
    let Some(m) = modified else {
        return false;
    };
    match now.duration_since(m) {
        Ok(elapsed) => elapsed < min_age,
        // Future clock skew: err on the side of safety.
        Err(_) => true,
    }
}

/// Scans `artwork_cache_dir` for hashed directories unreferenced in `store`.
pub async fn scan_orphan_artwork(
    store: &LibraryStore,
    artwork_cache_dir: &Path,
    min_age_secs: u64,
) -> Result<OrphanMediaReport> {
    let referenced: HashSet<String> = store
        .artwork_hashes()
        .await?
        .into_iter()
        .map(|(hash, _)| hash)
        .collect();
    let dir = artwork_cache_dir.to_path_buf();
    let min_age = Duration::from_secs(min_age_secs);
    tokio::task::spawn_blocking(move || scan_sync(&dir, &referenced, min_age))
        .await
        .map_err(|e| crate::Error::Invalid(format!("orphan scan task failed: {e}")))
}

fn scan_sync(
    artwork_cache_dir: &Path,
    referenced: &HashSet<String>,
    min_age: Duration,
) -> OrphanMediaReport {
    let mut report = OrphanMediaReport::default();
    let Ok(read) = std::fs::read_dir(artwork_cache_dir) else {
        return report;
    };
    let now = SystemTime::now();
    for entry in read.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_sha256_hex(&name) || referenced.contains(&name) {
            continue;
        }
        let (bytes, modified) = dir_size_and_mtime(&entry.path());
        if is_too_recent(modified, now, min_age) {
            report.skipped_recent = report.skipped_recent.saturating_add(1);
            continue;
        }
        let modified_ms = modified
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        report.total_bytes = report.total_bytes.saturating_add(bytes);
        report.entries.push(OrphanMediaEntry {
            hash: name,
            bytes,
            modified_ms,
        });
    }
    report.entries.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    report
}

/// Deletes the confirmed `hashes` from `artwork_cache_dir`, re-verifying against
/// `store` and the recency guard right before deleting each directory so a
/// newly re-referenced hash is never removed.
pub async fn delete_orphan_artwork(
    store: &LibraryStore,
    artwork_cache_dir: &Path,
    hashes: &[String],
    min_age_secs: u64,
) -> Result<OrphanCleanupOutcome> {
    let referenced: HashSet<String> = store
        .artwork_hashes()
        .await?
        .into_iter()
        .map(|(hash, _)| hash)
        .collect();
    let dir = artwork_cache_dir.to_path_buf();
    let hashes = hashes.to_vec();
    let min_age = Duration::from_secs(min_age_secs);
    tokio::task::spawn_blocking(move || delete_sync(&dir, &referenced, &hashes, min_age))
        .await
        .map_err(|e| crate::Error::Invalid(format!("orphan cleanup task failed: {e}")))
}

fn delete_sync(
    artwork_cache_dir: &Path,
    referenced: &HashSet<String>,
    hashes: &[String],
    min_age: Duration,
) -> OrphanCleanupOutcome {
    let mut outcome = OrphanCleanupOutcome::default();
    let now = SystemTime::now();
    for hash in hashes {
        if !is_sha256_hex(hash) || referenced.contains(hash) {
            outcome.skipped_count = outcome.skipped_count.saturating_add(1);
            continue;
        }
        let target = artwork_cache_dir.join(hash);
        if !target.is_dir() {
            outcome.skipped_count = outcome.skipped_count.saturating_add(1);
            continue;
        }
        let (bytes, modified) = dir_size_and_mtime(&target);
        if is_too_recent(modified, now, min_age) {
            outcome.skipped_count = outcome.skipped_count.saturating_add(1);
            continue;
        }
        if std::fs::remove_dir_all(&target).is_ok() {
            outcome.deleted_count = outcome.deleted_count.saturating_add(1);
            outcome.freed_bytes = outcome.freed_bytes.saturating_add(bytes);
        } else {
            outcome.skipped_count = outcome.skipped_count.saturating_add(1);
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Artwork, ArtworkKind, Game};

    #[tokio::test]
    async fn orphan_cleanup_detects_guards_recency_and_rechecks_references() {
        let store = LibraryStore::in_memory().await.unwrap();
        let dir = tempfile::tempdir().unwrap();

        let kept_hash = "a".repeat(64);
        let orphan_hash = "b".repeat(64);

        let mut game = Game::new("Celeste");
        game.id = "g-1".into();
        store.upsert_game(&game).await.unwrap();
        let art = Artwork {
            id: "art-1".into(),
            game_id: "g-1".into(),
            kind: ArtworkKind::Cover,
            source: "user".into(),
            content_hash: kept_hash.clone(),
            cached_path: format!("{kept_hash}/original.webp"),
            width: 600,
            height: 900,
            thumbnails: Vec::new(),
        };
        store.upsert_artwork(&art).await.unwrap();

        std::fs::create_dir_all(dir.path().join(&kept_hash)).unwrap();
        std::fs::write(dir.path().join(&kept_hash).join("original.webp"), b"kept").unwrap();
        std::fs::create_dir_all(dir.path().join(&orphan_hash)).unwrap();
        std::fs::write(
            dir.path().join(&orphan_hash).join("original.webp"),
            vec![0u8; 2048],
        )
        .unwrap();

        // With 300s recency guard, fresh orphan is skipped for safety.
        let recent = scan_orphan_artwork(&store, dir.path(), 300).await.unwrap();
        assert_eq!(recent.entries.len(), 0);
        assert_eq!(recent.skipped_recent, 1);

        // With 0s age threshold, orphan is detected and kept hash is untouched.
        let report = scan_orphan_artwork(&store, dir.path(), 0).await.unwrap();
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].hash, orphan_hash);
        assert_eq!(report.total_bytes, 2048);

        // Attempting to delete both orphan and kept only removes orphan.
        let outcome = delete_orphan_artwork(
            &store,
            dir.path(),
            &[kept_hash.clone(), orphan_hash.clone()],
            0,
        )
        .await
        .unwrap();
        assert_eq!(outcome.deleted_count, 1);
        assert_eq!(outcome.skipped_count, 1);
        assert_eq!(outcome.freed_bytes, 2048);
        assert!(dir.path().join(&kept_hash).exists());
        assert!(!dir.path().join(&orphan_hash).exists());
    }
}
