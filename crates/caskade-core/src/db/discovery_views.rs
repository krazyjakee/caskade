//! Offline library rediscovery queries (#222, #223, #224):
//! - **More like this** (`related_games`): offline similarity from cached library metadata.
//! - **Random game picker** (`pick_random_game`): library-wide randomizer respecting age limits.
//! - **Year in play** (`year_in_play`, `year_in_play_years`, `render_year_in_play_png`): local
//!   cross-device annual play recap with zero cloud or telemetry.
//! - **On this day** (`on_this_day`): games released on today's month & day in past years.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};

use serde::{Deserialize, Serialize};

/// Pure UTC millisecond -> `(year, month 1..=12, day 1..=31, hour 0..=23)`
/// using Howard Hinnant's civil-from-days algorithm (zero crate dependency).
fn utc_ymdh_from_ms(ms: i64) -> (i32, u32, u32, u32) {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let hour = sod / 3600;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m, d, hour)
}

/// Pure UTC `(year, month 1..=12, day 1..=31, hour 0..=23)` -> Unix ms.
fn utc_ms_from_ymdh(year: i32, month: u32, day: u32, hour: u32) -> i64 {
    let y = (year as i64) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    (days * 86_400 + (hour as i64) * 3600) * 1000
}

use super::LibraryStore;
use crate::Result;
use crate::model::{GameFilter, GameSort, GameSummary, ListGames};

/// Why a game appeared in **More like this** (#222).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RelatedReason {
    SameSeries,
    SharedGenre { genre: String },
    SharedTag { tag: String },
    SameEra { decade: i32 },
}

/// One related library game with its primary match reason (#222).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedGame {
    pub game: GameSummary,
    pub reason: RelatedReason,
    pub score: u32,
}

/// Scope for the library-wide random game picker (#223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RandomGameScope {
    #[default]
    CurrentFilter,
    Installed,
    NeverPlayed,
    Favourites,
    All,
}

/// Request parameters for picking a random game (#223).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RandomGameRequest {
    #[serde(default)]
    pub scope: RandomGameScope,
    #[serde(default)]
    pub filter: GameFilter,
    #[serde(default)]
    pub local_only: bool,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub exclude_game_id: Option<String>,
}

/// One game released on today's calendar date in a prior year (#224).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnThisDayGame {
    pub game: GameSummary,
    pub release_year: i32,
    pub years_ago: i32,
    pub round_anniversary: bool,
}

/// Top-played game entry inside [`YearInPlay`] (#224).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearTopGame {
    pub game_id: String,
    pub title: String,
    pub duration_ms: u64,
    pub sessions: u32,
}

/// Platform playtime breakdown inside [`YearInPlay`] (#224).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearPlatform {
    pub platform: String,
    pub duration_ms: u64,
    pub games: u32,
}

/// Household device playtime breakdown inside [`YearInPlay`] (#224).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearDevice {
    pub device_name: String,
    pub duration_ms: u64,
    pub sessions: u32,
}

/// Oldest game played in a year by original release year (#224).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearOldestGame {
    pub game_id: String,
    pub title: String,
    pub release_year: i32,
}

/// Local, offline annual play recap (#224).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearInPlay {
    pub year: i32,
    pub total_duration_ms: u64,
    pub session_count: u32,
    pub games_played: u32,
    pub top_games: Vec<YearTopGame>,
    pub top_platforms: Vec<YearPlatform>,
    pub by_device: Vec<YearDevice>,
    pub busiest_month: Option<u32>,
    pub busiest_hour: Option<u32>,
    pub oldest_game: Option<YearOldestGame>,
}

/// Extracts a normalised series root from a game title (strips `: subtitle`,
/// ` - subtitle`, trailing sequel numbers and Roman numerals).
fn series_stem(title: &str) -> Option<String> {
    let before_sep = title
        .split([':', '–', '—'])
        .next()
        .unwrap_or(title)
        .split(" - ")
        .next()
        .unwrap_or(title)
        .trim();
    let mut words: Vec<String> = before_sep
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    while let Some(last) = words.last() {
        let is_seq = last.chars().all(|c| c.is_ascii_digit())
            || matches!(
                last.as_str(),
                "ii" | "iii"
                    | "iv"
                    | "v"
                    | "vi"
                    | "vii"
                    | "viii"
                    | "ix"
                    | "x"
                    | "hd"
                    | "dx"
                    | "remastered"
                    | "remake"
                    | "definitive"
                    | "edition"
            );
        if is_seq && words.len() > 1 {
            words.pop();
        } else {
            break;
        }
    }
    let stem = words.join(" ");
    (stem.len() >= 4).then_some(stem)
}

fn parse_release_ymd(date: &str) -> Option<(i32, u32, u32)> {
    let mut parts = date.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if (1..=12).contains(&month) && (1..=31).contains(&day) {
        Some((year, month, day))
    } else {
        None
    }
}

fn parse_release_year(date: &str) -> Option<i32> {
    date.trim().split('-').next()?.parse::<i32>().ok()
}

fn random_index(len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_i64(crate::now_ms());
    (hasher.finish() as usize) % len
}

impl LibraryStore {
    /// Pages through `list_games_for_account` in 1,000-row chunks (the core's
    /// page ceiling) so offline discovery views scale to 10,000+ games.
    async fn list_all_visible(
        &self,
        mut query: ListGames,
        account: Option<&str>,
    ) -> Result<Vec<GameSummary>> {
        const CHUNK: u32 = 1000;
        const MAX_ITEMS: usize = 10_000;
        let mut out = Vec::new();
        query.offset = 0;
        query.limit = CHUNK;
        loop {
            let page = self.list_games_for_account(&query, account).await?;
            let batch_len = page.items.len();
            out.extend(page.items);
            if batch_len < CHUNK as usize
                || out.len() >= MAX_ITEMS
                || (out.len() as u64) >= page.total
            {
                break;
            }
            query.offset = query.offset.saturating_add(CHUNK);
        }
        Ok(out)
    }

    /// Returns up to `limit` library games related to `game_id`, computed
    /// entirely offline from cached metadata (#222).
    pub async fn related_games(
        &self,
        game_id: &str,
        account: Option<&str>,
        local_only: bool,
        limit: u32,
    ) -> Result<Vec<RelatedGame>> {
        let Some(target) = self.get_game(game_id).await? else {
            return Ok(Vec::new());
        };
        let target_stem = series_stem(&target.game.title);
        let target_genres: HashSet<String> = target
            .game
            .genres
            .iter()
            .map(|g| g.to_ascii_lowercase())
            .collect();
        let target_tags: HashSet<String> = target
            .game
            .tags
            .iter()
            .map(|t| t.to_ascii_lowercase())
            .collect();
        let target_year = target
            .game
            .release_date
            .as_deref()
            .and_then(parse_release_year);

        let items = self
            .list_all_visible(
                ListGames {
                    filter: GameFilter::All,
                    local_only,
                    sort: GameSort::Popular,
                    ..Default::default()
                },
                account,
            )
            .await?;

        let mut scored: Vec<RelatedGame> = Vec::new();
        for candidate in items {
            if candidate.id == game_id || candidate.admin_pin_needed {
                continue;
            }
            let mut score = 0u32;
            let mut primary_reason: Option<RelatedReason> = None;

            if let (Some(ts), Some(cs)) = (&target_stem, series_stem(&candidate.title))
                && ts == &cs
            {
                score += 100;
                primary_reason = Some(RelatedReason::SameSeries);
            }

            let mut matched_genre: Option<String> = None;
            for g in &candidate.genres {
                if target_genres.contains(&g.to_ascii_lowercase()) {
                    score += 25;
                    if matched_genre.is_none() {
                        matched_genre = Some(g.clone());
                    }
                }
            }
            if primary_reason.is_none()
                && let Some(genre) = matched_genre
            {
                primary_reason = Some(RelatedReason::SharedGenre { genre });
            }

            let mut matched_tag: Option<String> = None;
            for t in &candidate.tags {
                if target_tags.contains(&t.to_ascii_lowercase()) {
                    score += 15;
                    if matched_tag.is_none() {
                        matched_tag = Some(t.clone());
                    }
                }
            }
            if primary_reason.is_none()
                && let Some(tag) = matched_tag
            {
                primary_reason = Some(RelatedReason::SharedTag { tag });
            }

            if let (Some(ty), Some(cy)) = (
                target_year,
                candidate
                    .release_date
                    .as_deref()
                    .and_then(parse_release_year),
            ) && (ty - cy).abs() <= 3
            {
                score += 10;
                if primary_reason.is_none() && score >= 10 {
                    primary_reason = Some(RelatedReason::SameEra {
                        decade: (ty / 10) * 10,
                    });
                }
            }

            if score >= 15
                && let Some(reason) = primary_reason
            {
                scored.push(RelatedGame {
                    game: candidate,
                    reason,
                    score,
                });
            }
        }

        scored.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.game.title.cmp(&b.game.title))
        });
        scored.truncate(limit.clamp(1, 24) as usize);
        Ok(scored)
    }

    /// Picks a random visible game matching `req` for `account` (#223),
    /// avoiding `req.exclude_game_id` whenever another candidate exists.
    pub async fn pick_random_game(
        &self,
        req: &RandomGameRequest,
        account: Option<&str>,
    ) -> Result<Option<GameSummary>> {
        let filter = match req.scope {
            RandomGameScope::CurrentFilter => req.filter,
            RandomGameScope::Installed => GameFilter::Installed,
            RandomGameScope::NeverPlayed => GameFilter::All,
            RandomGameScope::Favourites => GameFilter::Favorites,
            RandomGameScope::All => GameFilter::All,
        };
        let query = ListGames {
            filter,
            local_only: req.local_only,
            platform: match req.scope {
                RandomGameScope::CurrentFilter => req.platform.clone(),
                _ => None,
            },
            query: match req.scope {
                RandomGameScope::CurrentFilter => req.query.clone(),
                _ => None,
            },
            sort: GameSort::Title,
            offset: 0,
            limit: 1000,
        };
        let items = self.list_all_visible(query, account).await?;
        let candidates: Vec<GameSummary> = items
            .into_iter()
            .filter(|g| !g.admin_pin_needed)
            .filter(|g| {
                req.scope != RandomGameScope::NeverPlayed
                    || (g.playtime_ms == 0 && g.last_played_at_ms.is_none())
            })
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }
        let filtered: Vec<&GameSummary> = match req.exclude_game_id.as_deref() {
            Some(excluded) if candidates.len() > 1 => {
                candidates.iter().filter(|g| g.id != excluded).collect()
            }
            _ => candidates.iter().collect(),
        };
        let pool = if filtered.is_empty() {
            candidates.iter().collect::<Vec<_>>()
        } else {
            filtered
        };
        Ok(Some(pool[random_index(pool.len())].clone()))
    }

    /// Returns games in the user's library whose exact release date (`YYYY-MM-DD`)
    /// matches `month` and `day` in a year prior to `current_year` (#224).
    pub async fn on_this_day(
        &self,
        month: u32,
        day: u32,
        current_year: i32,
        account: Option<&str>,
        local_only: bool,
        limit: u32,
    ) -> Result<Vec<OnThisDayGame>> {
        let items = self
            .list_all_visible(
                ListGames {
                    filter: GameFilter::All,
                    local_only,
                    sort: GameSort::Released,
                    ..Default::default()
                },
                account,
            )
            .await?;
        let mut out = Vec::new();
        for game in items {
            if game.admin_pin_needed {
                continue;
            }
            let Some(date) = game.release_date.as_deref() else {
                continue;
            };
            let Some((y, m, d)) = parse_release_ymd(date) else {
                continue;
            };
            if m == month && d == day && y < current_year {
                let years_ago = current_year - y;
                let round_anniversary = years_ago >= 5 && years_ago % 5 == 0;
                out.push(OnThisDayGame {
                    game,
                    release_year: y,
                    years_ago,
                    round_anniversary,
                });
            }
        }
        out.sort_by(|a, b| {
            b.round_anniversary
                .cmp(&a.round_anniversary)
                .then_with(|| b.years_ago.cmp(&a.years_ago))
                .then_with(|| a.game.title.cmp(&b.game.title))
        });
        out.truncate(limit.clamp(1, 24) as usize);
        Ok(out)
    }

    /// Returns distinct calendar years (newest first) that have recorded play sessions (#224).
    pub async fn year_in_play_years(&self) -> Result<Vec<i32>> {
        let starts: Vec<(i64,)> =
            sqlx::query_as("SELECT started_at_ms FROM play_sessions WHERE duration_ms > 0")
                .fetch_all(&self.pool)
                .await?;
        let mut years: Vec<i32> = starts
            .into_iter()
            .map(|(ms,)| utc_ymdh_from_ms(ms).0)
            .collect();
        years.sort_unstable();
        years.dedup();
        years.reverse();
        Ok(years)
    }

    /// Aggregates local and synced play sessions for `year` into a private,
    /// offline annual recap (#224).
    pub async fn year_in_play(&self, year: i32, account: Option<&str>) -> Result<YearInPlay> {
        let start_dt = utc_ms_from_ymdh(year, 1, 1, 0);
        let end_dt = utc_ms_from_ymdh(year + 1, 1, 1, 0);

        let rows: Vec<(String, i64, i64, Option<String>)> = sqlx::query_as(
            "SELECT game_id, started_at_ms, duration_ms, device_id
             FROM play_sessions
             WHERE started_at_ms >= ? AND started_at_ms < ? AND duration_ms > 0",
        )
        .bind(start_dt)
        .bind(end_dt)
        .fetch_all(&self.pool)
        .await?;

        let visible_items = self
            .list_all_visible(
                ListGames {
                    filter: GameFilter::All,
                    local_only: false,
                    sort: GameSort::Title,
                    ..Default::default()
                },
                account,
            )
            .await?;
        let visible: HashMap<String, GameSummary> = visible_items
            .into_iter()
            .filter(|g| !g.admin_pin_needed)
            .map(|g| (g.id.clone(), g))
            .collect();

        let device_rows: Vec<(String, String)> =
            sqlx::query_as("SELECT endpoint_id, name FROM paired_devices")
                .fetch_all(&self.pool)
                .await
                .unwrap_or_default();
        let device_names: HashMap<String, String> = device_rows.into_iter().collect();

        let mut total_duration_ms = 0u64;
        let mut session_count = 0u32;
        let mut by_game: HashMap<String, (u64, u32)> = HashMap::new();
        let mut by_platform: HashMap<String, (u64, HashSet<String>)> = HashMap::new();
        let mut by_device: HashMap<String, (u64, u32)> = HashMap::new();
        let mut by_month: [u64; 12] = [0; 12];
        let mut by_hour: [u64; 24] = [0; 24];
        let mut oldest: Option<YearOldestGame> = None;

        for (game_id, started_ms, duration_ms, device_id) in rows {
            let Some(game) = visible.get(&game_id) else {
                continue;
            };
            let dur = duration_ms.max(0) as u64;
            total_duration_ms = total_duration_ms.saturating_add(dur);
            session_count = session_count.saturating_add(1);

            let entry = by_game.entry(game_id.clone()).or_default();
            entry.0 = entry.0.saturating_add(dur);
            entry.1 = entry.1.saturating_add(1);

            let platform = game
                .platforms
                .first()
                .cloned()
                .unwrap_or_else(|| "PC".to_owned());
            let plat = by_platform.entry(platform).or_default();
            plat.0 = plat.0.saturating_add(dur);
            plat.1.insert(game_id.clone());

            let dev_label = match device_id.as_deref() {
                None | Some("this-device") => crate::tr!("This device"),
                Some(id) => device_names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| crate::tr!("Another device")),
            };
            let dev = by_device.entry(dev_label).or_default();
            dev.0 = dev.0.saturating_add(dur);
            dev.1 = dev.1.saturating_add(1);

            let (_, month, _, hour) = utc_ymdh_from_ms(started_ms);
            let m_idx = month.saturating_sub(1) as usize;
            if m_idx < 12 {
                by_month[m_idx] = by_month[m_idx].saturating_add(dur);
            }
            let h_idx = hour as usize;
            if h_idx < 24 {
                by_hour[h_idx] = by_hour[h_idx].saturating_add(dur);
            }

            if let Some(ry) = game.release_date.as_deref().and_then(parse_release_year) {
                let replace = match &oldest {
                    None => true,
                    Some(cur) => ry < cur.release_year,
                };
                if replace {
                    oldest = Some(YearOldestGame {
                        game_id: game.id.clone(),
                        title: game.title.clone(),
                        release_year: ry,
                    });
                }
            }
        }

        let mut top_games: Vec<YearTopGame> = by_game
            .into_iter()
            .filter_map(|(game_id, (duration_ms, sessions))| {
                let game = visible.get(&game_id)?;
                Some(YearTopGame {
                    game_id,
                    title: game.title.clone(),
                    duration_ms,
                    sessions,
                })
            })
            .collect();
        top_games.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
        let games_played = top_games.len() as u32;
        top_games.truncate(10);

        let mut top_platforms: Vec<YearPlatform> = by_platform
            .into_iter()
            .map(|(platform, (duration_ms, games))| YearPlatform {
                platform,
                duration_ms,
                games: games.len() as u32,
            })
            .collect();
        top_platforms.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
        top_platforms.truncate(6);

        let mut devices: Vec<YearDevice> = by_device
            .into_iter()
            .map(|(device_name, (duration_ms, sessions))| YearDevice {
                device_name,
                duration_ms,
                sessions,
            })
            .collect();
        devices.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));

        let busiest_month = by_month
            .iter()
            .enumerate()
            .filter(|(_, v)| **v > 0)
            .max_by_key(|(_, v)| **v)
            .map(|(i, _)| (i + 1) as u32);

        let busiest_hour = by_hour
            .iter()
            .enumerate()
            .filter(|(_, v)| **v > 0)
            .max_by_key(|(_, v)| **v)
            .map(|(i, _)| i as u32);

        Ok(YearInPlay {
            year,
            total_duration_ms,
            session_count,
            games_played,
            top_games,
            top_platforms,
            by_device: devices,
            busiest_month,
            busiest_hour,
            oldest_game: oldest,
        })
    }

    /// Returns distinct platforms and genres currently present in the library
    /// for local phrase search suggestions (#221).
    pub async fn library_facets(&self) -> Result<(Vec<String>, Vec<String>)> {
        let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT record_json->>'$.platforms', record_json->>'$.genres' FROM games WHERE hidden = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut p_counts: HashMap<String, usize> = HashMap::new();
        let mut g_counts: HashMap<String, usize> = HashMap::new();
        for (p_json, g_json) in rows {
            if let Some(raw) = p_json
                && let Ok(list) = serde_json::from_str::<Vec<String>>(&raw)
            {
                for item in list {
                    if !item.trim().is_empty() {
                        *p_counts.entry(item).or_default() += 1;
                    }
                }
            }
            if let Some(raw) = g_json
                && let Ok(list) = serde_json::from_str::<Vec<String>>(&raw)
            {
                for item in list {
                    if !item.trim().is_empty() {
                        *g_counts.entry(item).or_default() += 1;
                    }
                }
            }
        }
        let mut platforms: Vec<(String, usize)> = p_counts.into_iter().collect();
        platforms.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut genres: Vec<(String, usize)> = g_counts.into_iter().collect();
        genres.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok((
            platforms.into_iter().map(|(k, _)| k).collect(),
            genres.into_iter().map(|(k, _)| k).collect(),
        ))
    }
}

/// Renders a clean, self-contained local PNG summary card for [`YearInPlay`]
/// without external fonts or network access (#224).
pub fn render_year_in_play_png(summary: &YearInPlay) -> Result<Vec<u8>> {
    use image::{ImageBuffer, Rgba};
    let width = 800u32;
    let height = 450u32;
    let mut img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(width, height);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        let t = (y as f32) / (height as f32);
        let r = (14.0 + 10.0 * t) as u8;
        let g = (17.0 + 14.0 * t) as u8;
        let b = (28.0 + 26.0 * t) as u8;
        // Subtle top accent stripe.
        if y < 6 {
            *pixel = Rgba([56, 189, 248, 255]);
        } else if (x == 24 || x == width - 25) && (24..height - 24).contains(&y)
            || (y == 24 || y == height - 25) && (24..width - 24).contains(&x)
        {
            *pixel = Rgba([51, 65, 85, 255]);
        } else {
            *pixel = Rgba([r, g, b, 255]);
        }
    }
    // Proportional horizontal bars for top games (visual card representation).
    let max_dur = summary
        .top_games
        .first()
        .map(|g| g.duration_ms.max(1))
        .unwrap_or(1);
    for (idx, game) in summary.top_games.iter().take(5).enumerate() {
        let y0 = 120 + (idx as u32) * 52;
        let bar_w = (((game.duration_ms as f64) / (max_dur as f64)) * 680.0).max(24.0) as u32;
        for y in y0..(y0 + 28).min(height - 32) {
            for x in 60..(60 + bar_w).min(width - 60) {
                img.put_pixel(x, y, Rgba([56, 189, 248, 220]));
            }
        }
    }
    let mut out = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut out);
    img.write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| crate::Error::Invalid(format!("failed to encode summary image: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Game, GameEntry, InstallState, PlaySession, SourceId};

    async fn seed_game(
        store: &LibraryStore,
        id: &str,
        title: &str,
        genres: &[&str],
        platforms: &[&str],
        release_date: Option<&str>,
        installed: bool,
    ) -> String {
        let mut game = Game::new(title);
        game.id = id.into();
        game.genres = genres.iter().map(|s| (*s).to_owned()).collect();
        game.platforms = platforms.iter().map(|s| (*s).to_owned()).collect();
        game.release_date = release_date.map(str::to_owned);
        store.upsert_game(&game).await.unwrap();
        let mut entry = GameEntry::new(id, SourceId::new("manual"), id);
        if installed {
            entry.state = InstallState::Installed;
        }
        let entry_id = entry.id.clone();
        store.upsert_entry(&entry).await.unwrap();
        entry_id
    }

    #[tokio::test]
    async fn related_games_ranks_series_then_genres_offline() {
        let store = LibraryStore::in_memory().await.unwrap();
        seed_game(
            &store,
            "zelda-1",
            "The Legend of Zelda: Ocarina of Time",
            &["Adventure", "RPG"],
            &["N64"],
            Some("1998-11-21"),
            true,
        )
        .await;
        seed_game(
            &store,
            "zelda-2",
            "The Legend of Zelda: Majora's Mask",
            &["Adventure", "RPG"],
            &["N64"],
            Some("2000-04-27"),
            true,
        )
        .await;
        seed_game(
            &store,
            "chrono",
            "Chrono Trigger",
            &["RPG"],
            &["SNES"],
            Some("1995-03-11"),
            true,
        )
        .await;
        seed_game(
            &store,
            "tetris",
            "Tetris",
            &["Puzzle"],
            &["Game Boy"],
            Some("1989-06-14"),
            true,
        )
        .await;

        let related = store
            .related_games("zelda-1", None, false, 5)
            .await
            .unwrap();
        assert_eq!(related.len(), 2);
        assert_eq!(related[0].game.id, "zelda-2");
        assert_eq!(related[0].reason, RelatedReason::SameSeries);
        assert_eq!(related[1].game.id, "chrono");
        assert!(matches!(
            related[1].reason,
            RelatedReason::SharedGenre { .. }
        ));
    }

    #[tokio::test]
    async fn random_picker_respects_scope_and_exclusion() {
        let store = LibraryStore::in_memory().await.unwrap();
        seed_game(&store, "g1", "Alpha", &["RPG"], &["PC"], None, true).await;
        seed_game(&store, "g2", "Beta", &["RPG"], &["PC"], None, true).await;
        seed_game(&store, "g3", "Gamma", &["RPG"], &["PC"], None, false).await;

        let picked = store
            .pick_random_game(
                &RandomGameRequest {
                    scope: RandomGameScope::Installed,
                    exclude_game_id: Some("g1".into()),
                    ..Default::default()
                },
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(picked.id, "g2");
    }

    #[tokio::test]
    async fn on_this_day_matches_exact_month_day_and_skips_year_only() {
        let store = LibraryStore::in_memory().await.unwrap();
        seed_game(
            &store,
            "g-exact",
            "Super Metroid",
            &["Adventure"],
            &["SNES"],
            Some("1994-03-19"),
            true,
        )
        .await;
        seed_game(
            &store,
            "g-other-day",
            "Different Day",
            &["Adventure"],
            &["SNES"],
            Some("1994-05-01"),
            true,
        )
        .await;
        assert_eq!(parse_release_ymd("1994"), None);

        let hits = store
            .on_this_day(3, 19, 2024, None, false, 10)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].game.id, "g-exact");
        assert_eq!(hits[0].years_ago, 30);
        assert!(hits[0].round_anniversary);
    }

    #[tokio::test]
    async fn year_in_play_aggregates_sessions_and_renders_png() {
        let store = LibraryStore::in_memory().await.unwrap();
        let entry_id = seed_game(
            &store,
            "g-old",
            "Doom",
            &["Shooter"],
            &["PC"],
            Some("1993-12-10"),
            true,
        )
        .await;
        let started = utc_ms_from_ymdh(2025, 11, 5, 20);
        let session = PlaySession {
            id: "sess-1".into(),
            game_id: "g-old".into(),
            entry_id,
            started_at_ms: started,
            ended_at_ms: Some(started + 3_600_000),
            duration_ms: 3_600_000,
            heartbeat_at_ms: started + 3_600_000,
            tracking: None,
        };
        store.upsert_session(&session).await.unwrap();

        let years = store.year_in_play_years().await.unwrap();
        assert_eq!(years, vec![2025]);

        let recap = store.year_in_play(2025, None).await.unwrap();
        assert_eq!(recap.total_duration_ms, 3_600_000);
        assert_eq!(recap.games_played, 1);
        assert_eq!(recap.busiest_month, Some(11));
        assert_eq!(recap.busiest_hour, Some(20));
        assert_eq!(recap.oldest_game.as_ref().unwrap().release_year, 1993);

        let png = render_year_in_play_png(&recap).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
