//! Library data for views: pages, search, details, totals and sessions,
//! and the changes a view makes. Every call goes through the app layer's
//! commands (`caskade_app::commands`), so permissions, the signed-in account
//! and the bus events come from the core.

use caskade_app::commands::{collections, game_edit, library};
use caskade_core::{
    accounts::AccountService,
    bus::Bus,
    db::{LibraryStore, OnThisDayGame, RandomGameRequest, RelatedGame, YearInPlay},
    error::ErrorReport,
    launch::LaunchService,
    library_phrase::ParsedSearchPhrase,
    model::{
        BulkGameResult, Collection, CollectionSummary, GameDetails, GameEdit, GameFilter, GamePage,
        GameSummary, LibraryStats, ListGames, PlatformSummary, PlaySession, SaveCollection,
        TitleLetter,
    },
};

/// The most summaries one page holds (#107): a view pages through the rest.
pub const PAGE_LIMIT: u32 = 100;

/// The results the top bar's search shows.
pub const SEARCH_LIMIT: u32 = 6;

type Result<T> = std::result::Result<T, ErrorReport>;

/// What library views read and change, over one app's services.
#[derive(Clone)]
pub struct Library {
    store: LibraryStore,
    accounts: AccountService,
    launch: LaunchService,
    bus: Bus,
}

impl Library {
    pub fn new(
        store: LibraryStore,
        accounts: AccountService,
        launch: LaunchService,
        bus: Bus,
    ) -> Self {
        Self {
            store,
            accounts,
            launch,
            bus,
        }
    }

    /// The library's data in a running app.
    pub fn of(services: &caskade_app::start::Services) -> Self {
        Self::new(
            services.store.clone(),
            services.accounts.clone(),
            services.launch.clone(),
            services.bus.clone(),
        )
    }

    pub(crate) fn store(&self) -> &LibraryStore {
        &self.store
    }

    pub(crate) fn bus(&self) -> &Bus {
        &self.bus
    }

    /// A page of the library as the signed-in account sees it; at most
    /// [`PAGE_LIMIT`] summaries, whatever `query.limit` asks.
    pub async fn page(&self, query: &ListGames) -> Result<GamePage> {
        let query = ListGames {
            limit: query.limit.clamp(1, PAGE_LIMIT),
            ..query.clone()
        };
        library::list_games(&self.store, &self.accounts, &query).await
    }

    /// The top bar's search: the best [`SEARCH_LIMIT`] matches for `text`
    /// across the whole library. Empty/whitespace queries short-circuit without
    /// hitting SQLite.
    pub async fn search(&self, text: &str) -> Result<GamePage> {
        if text.trim().is_empty() {
            return Ok(GamePage {
                items: Vec::new(),
                total: 0,
            });
        }
        let query = ListGames {
            query: Some(text.to_owned()),
            limit: SEARCH_LIMIT,
            ..ListGames::default()
        };
        library::list_games(&self.store, &self.accounts, &query).await
    }

    /// A game with its releases; `None` when there is no such game.
    pub async fn game(&self, id: &str) -> Result<Option<GameDetails>> {
        library::get_game(&self.store, id).await
    }

    /// The library's totals.
    pub async fn stats(&self) -> Result<LibraryStats> {
        library::library_stats(&self.store, &self.accounts).await
    }

    pub async fn stats_for_scope(&self, local_only: bool) -> Result<LibraryStats> {
        library::library_stats_for_scope(&self.store, &self.accounts, local_only).await
    }

    /// The platforms of a filter's games.
    pub async fn platforms(&self, filter: GameFilter) -> Result<Vec<PlatformSummary>> {
        self.platforms_for_scope(filter, false).await
    }

    pub async fn platforms_for_scope(
        &self,
        filter: GameFilter,
        local_only: bool,
    ) -> Result<Vec<PlatformSummary>> {
        library::library_platforms(&self.store, &self.accounts, filter, local_only).await
    }

    /// Where each initial letter starts in a title-sorted query.
    pub async fn letters(&self, query: &ListGames) -> Result<Vec<TitleLetter>> {
        library::title_letters(&self.store, &self.accounts, query).await
    }

    /// Play sessions, newest first: a game's, or the most recent ones.
    pub async fn sessions(&self, game_id: Option<&str>, limit: u32) -> Result<Vec<PlaySession>> {
        library::list_sessions(&self.store, &self.launch, game_id, limit).await
    }

    /// A page of the hidden games, by title.
    pub async fn hidden(&self, offset: u32, limit: u32) -> Result<GamePage> {
        library::hidden_games(&self.store, offset, limit.clamp(1, PAGE_LIMIT)).await
    }

    /// Marks a game as a favourite, or not.
    pub async fn set_favorite(&self, id: &str, favorite: bool) -> Result<()> {
        library::set_game_favorite(&self.store, &self.bus, id, favorite).await
    }

    /// Hides a game, or shows it again.
    pub async fn set_hidden(&self, id: &str, hidden: bool) -> Result<()> {
        library::set_game_hidden(&self.store, &self.bus, id, hidden).await
    }

    /// The release a game's Play starts; `None` for the first that can.
    pub async fn set_default_entry(&self, id: &str, entry_id: Option<&str>) -> Result<()> {
        library::set_game_default_entry(&self.store, &self.bus, id, entry_id).await
    }

    /// The signed-in account's collections, as their cards show them.
    pub async fn collections(&self) -> Result<Vec<CollectionSummary>> {
        collections::list_collections(&self.store, &self.accounts).await
    }

    /// A collection, with a manual one's games in the order they were
    /// added; `None` when it's gone.
    pub async fn collection(&self, id: &str) -> Result<Option<Collection>> {
        collections::get_collection(&self.store, &self.accounts, id).await
    }

    /// Pins a collection to the top of the list, or unpins it.
    pub async fn set_collection_pinned(&self, id: &str, pinned: bool) -> Result<()> {
        collections::set_collection_pinned(&self.store, &self.accounts, id, pinned).await
    }

    /// Deletes a collection; its games stay in the library.
    pub async fn delete_collection(&self, id: &str) -> Result<bool> {
        collections::delete_collection(&self.store, &self.accounts, id).await
    }

    /// A page of a collection's games.
    pub async fn collection_games(&self, id: &str, offset: u32, limit: u32) -> Result<GamePage> {
        collections::collection_games(
            &self.store,
            &self.accounts,
            id,
            offset,
            limit.clamp(1, PAGE_LIMIT),
        )
        .await
    }

    /// Makes a collection or changes one.
    pub async fn save_collection(&self, collection: &SaveCollection) -> Result<Collection> {
        collections::save_collection(&self.store, &self.accounts, collection).await
    }

    /// Adds games to the end of a manual collection.
    pub async fn add_to_collection(&self, id: &str, game_ids: &[String]) -> Result<()> {
        collections::add_to_collection(&self.store, &self.accounts, id, game_ids).await
    }

    /// Takes games out of a manual collection.
    pub async fn remove_from_collection(&self, id: &str, game_ids: &[String]) -> Result<()> {
        collections::remove_from_collection(&self.store, &self.accounts, id, game_ids).await
    }

    /// The manual collections a game is in.
    pub async fn game_collections(&self, game_id: &str) -> Result<Vec<String>> {
        collections::game_collections(&self.store, &self.accounts, game_id).await
    }

    /// Every game `query` finds, in its order, for "select all" (at most
    /// 10,000).
    pub async fn game_ids(&self, query: &ListGames) -> Result<Vec<String>> {
        game_edit::library_game_ids(&self.store, &self.accounts, query.clone()).await
    }

    /// One edit on many games: what it would change (`apply` false, which
    /// saves nothing), or what it changed.
    pub async fn bulk_edit(
        &self,
        game_ids: Vec<String>,
        edit: GameEdit,
        apply: bool,
    ) -> Result<Vec<BulkGameResult>> {
        game_edit::games_bulk_edit(&self.store, &self.bus, game_ids, edit, apply).await
    }

    /// Games related to `game_id` computed offline (#222).
    pub async fn related(
        &self,
        game_id: &str,
        local_only: bool,
        limit: u32,
    ) -> Result<Vec<RelatedGame>> {
        library::related_games(&self.store, &self.accounts, game_id, local_only, limit).await
    }

    /// Picks a random visible game matching `request` (#223).
    pub async fn pick_random(&self, request: &RandomGameRequest) -> Result<Option<GameSummary>> {
        library::pick_random_game(&self.store, &self.accounts, request).await
    }

    /// Games released on `(month, day)` in earlier years (#224).
    pub async fn on_this_day(
        &self,
        month: u32,
        day: u32,
        current_year: i32,
        local_only: bool,
        limit: u32,
    ) -> Result<Vec<OnThisDayGame>> {
        library::on_this_day(
            &self.store,
            &self.accounts,
            month,
            day,
            current_year,
            local_only,
            limit,
        )
        .await
    }

    /// Distinct calendar years with recorded play sessions (#224).
    pub async fn year_in_play_years(&self) -> Result<Vec<i32>> {
        library::year_in_play_years(&self.store).await
    }

    /// Local annual play recap for `year` (#224).
    pub async fn year_in_play(&self, year: i32) -> Result<YearInPlay> {
        library::year_in_play(&self.store, &self.accounts, year).await
    }

    /// Saves a local PNG summary card for `year` (#224).
    pub async fn year_in_play_export_png(&self, year: i32, path: std::path::PathBuf) -> Result<()> {
        library::year_in_play_export_png(&self.store, &self.accounts, year, path).await
    }

    /// Parses a natural search phrase against library platforms/genres (#221).
    pub async fn parse_phrase(&self, query: &str) -> Result<Option<ParsedSearchPhrase>> {
        library::parse_search_phrase(&self.store, query).await
    }
}
