//! The library view (#99): the toolbar (sort, grid or list, the platform
//! it's narrowed to, the search it shows), the virtual grid or list of the
//! route's games, the alphabet bar when it's sorted by title, and what it
//! says when there are none or they didn't load. LB and RB step through the
//! filters.

use super::collection_dialog::{CollectionDialog, smart_preset};
use super::platform_grid::{self, PlatformGrid, breakdown};
use super::random_picker::RandomGameDialog;
use super::selection::use_selection_provider;
use super::selection_bar::{AllIdsProp, SelectionBar};
use super::web::{AddWebGame, WebMosaic, use_web_games};
use super::{Events, Layout, VirtualLibrary};
use crate::data::{DataSource, Query, use_library, use_query};
use crate::input::{Bind, use_input_action};
use crate::router::{LIBRARY_FILTERS, LibraryRoute, Route, RouteLink, use_router};
use crate::ui::{ErrorNotice, Select, SelectOption, Svg, Tooltip, icons};
use caskade_core::devices::DevicesStatus;
use caskade_core::error::ErrorReport;
use caskade_core::model::TitleLetter;
use caskade_core::model::{GameFilter, GameSort, ListGames};
use caskade_ui_data::{Changed, Key as DataKey};
use caskade_ui_i18n::{t, tp};
use caskade_ui_input::Action;
use dioxus_native::prelude::*;
use tokio::sync::broadcast;

/// The fewest games that get the alphabet bar.
const ALPHABET_BAR_MIN_GAMES: u64 = 50;

/// The reachability of all paired devices, read once for the view.
#[derive(Clone, Copy)]
pub(super) struct LibraryDevices(pub Query<Option<DevicesStatus>>);

/// One library sort with its id and translated label.
pub(super) fn sort_entry(sort: GameSort) -> (GameSort, &'static str, String) {
    match sort {
        GameSort::Recent => (sort, "recent", tp!("library sort", "Recently played")),
        GameSort::Title => (sort, "title", tp!("library sort", "Title")),
        GameSort::Popular => (sort, "popular", tp!("library sort", "Popular")),
        GameSort::Playtime => (sort, "playtime", tp!("library sort", "Playtime")),
        GameSort::Added => (sort, "added", tp!("library sort", "Recently added")),
        GameSort::Released => (sort, "released", tp!("library sort", "Release date")),
    }
}

/// The sorts, in the menu's order, with their names.
fn sorts() -> [(GameSort, &'static str, String); 6] {
    [
        GameSort::Recent,
        GameSort::Title,
        GameSort::Popular,
        GameSort::Playtime,
        GameSort::Added,
        GameSort::Released,
    ]
    .map(sort_entry)
}

/// The library's href with `change` made to `library`.
pub fn library_href(library: &LibraryRoute, change: impl FnOnce(&mut LibraryRoute)) -> String {
    let mut next = library.clone();
    next.opening = false;
    change(&mut next);
    Route::Library(next).href()
}

/// Where each title letter starts in the games `query` lists, for the
/// alphabet bar.
fn use_title_letters(query: ReadSignal<ListGames>) -> Query<Vec<TitleLetter>> {
    use_query(DataKey::Summary, move |library| {
        let query = query();
        // Only a sort by title shows the letters (#111).
        async move {
            if query.sort == GameSort::Title {
                library.letters(&query).await
            } else {
                Ok(Vec::new())
            }
        }
    })
}

/// Files dropped on the library install: a shortcut, a game's program or
/// folder, an installer or an archive. The core works out what each installs
/// and the install confirmation opens with it. Whether files are over the
/// window now, and why the last drop failed.
fn use_library_drop() -> (Signal<bool>, Signal<Option<String>>) {
    let mut over = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let jobs = use_context::<DataSource>().jobs;
    use_hook(move || {
        if !jobs.takes_requests() {
            return;
        }
        let mut drops = crate::drops::drops().subscribe();
        spawn(async move {
            loop {
                let event = match drops.recv().await {
                    Ok(event) => event,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                match event {
                    crate::drops::DropEvent::Over => over.set(true),
                    crate::drops::DropEvent::Left => over.set(false),
                    crate::drops::DropEvent::Dropped(paths) => {
                        over.set(false);
                        error.set(None);
                        for path in paths {
                            let jobs = jobs.clone();
                            let path = path.display().to_string();
                            let result = caskade_app::runtime::spawn(async move {
                                jobs.request_dropped(path).await
                            })
                            .await
                            .unwrap_or_else(|_| Err(t!("Could not add the dropped file.")));
                            if let Err(message) = result {
                                error.set(Some(message));
                            }
                        }
                    }
                }
            }
        });
    });
    (over, error)
}

#[component]
pub fn LibraryView(library: LibraryRoute) -> Element {
    let router = use_router();
    let source = use_context::<DataSource>();
    let devices = crate::data::status::use_devices();
    use_context_provider(|| LibraryDevices(devices));
    let web = library.filter == GameFilter::Web;
    let query = ListGames {
        filter: library.filter,
        local_only: !library.show_remote,
        sort: library.sort,
        query: library.q.clone(),
        platform: library.platform.clone(),
        ..ListGames::default()
    };
    let mut query_sig = use_signal(|| query.clone());
    // Page-0 total or initial failure reported by `VirtualLibrary`.
    let mut grid_status = use_signal(|| None::<Result<u64, ErrorReport>>);
    if *query_sig.peek() != query {
        query_sig.set(query.clone());
        if grid_status.peek().is_some() {
            grid_status.set(None);
        }
    }
    // When the grid is unmounted (empty or initial error), a library change
    // remounts it so it loads again.
    use_hook({
        let mut events = source.events.subscribe();
        move || {
            spawn(async move {
                loop {
                    let stale = match events.recv().await {
                        Ok(event) => Changed::from_event(&event).affects(&DataKey::Games),
                        Err(broadcast::error::RecvError::Lagged(_)) => true,
                        Err(broadcast::error::RecvError::Closed) => break,
                    };
                    if stale && matches!(&*grid_status.peek(), Some(Ok(0) | Err(_))) {
                        grid_status.set(None);
                    }
                }
            });
        }
    });
    let letters = use_title_letters(query_sig.into());
    // The Web tab shows its games as a mosaic, every one at once.
    let mosaic_query = use_web_games(query_sig.into());
    let (total, error) = if web {
        match &*mosaic_query.read() {
            Some(Ok(games)) => (Some(games.len() as u64), None),
            Some(Err(error)) => (None, Some(error.clone())),
            None => (None, None),
        }
    } else {
        match &*grid_status.read() {
            Some(Ok(total)) => (Some(*total), None),
            Some(Err(error)) => (None, Some(error.clone())),
            None => (None, None),
        }
    };
    let alphabet = !web
        && library.sort == GameSort::Title
        && total.is_some_and(|total| total >= ALPHABET_BAR_MIN_GAMES);
    let mosaic = if web {
        mosaic_query
            .read()
            .as_ref()
            .and_then(|games| games.as_ref().ok().cloned())
            .filter(|games| !games.is_empty())
    } else {
        None
    };
    // Emulated's games by platform, when they span several.
    let platforms_query = use_query(DataKey::Summary, move |data| {
        let query = query_sig();
        async move {
            let wanted = query.filter == GameFilter::Emulated
                && query.platform.is_none()
                && query.query.is_none();
            if wanted {
                data.platforms_for_scope(GameFilter::Emulated, query.local_only)
                    .await
            } else {
                Ok(Vec::new())
            }
        }
    });
    let platforms_loading = platform_grid::wanted(&library) && platforms_query.read().is_none();
    let platforms = platforms_query
        .read()
        .as_ref()
        .and_then(|list| list.as_ref().ok())
        .and_then(|list| breakdown(&library, list));
    let letters = if alphabet {
        letters
            .read()
            .as_ref()
            .and_then(|letters| letters.as_ref().ok().cloned())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // LB and RB step through the filters, in place.
    let step = move |by: isize| {
        let Route::Library(library) = router.peek() else {
            return false;
        };
        let at = LIBRARY_FILTERS
            .iter()
            .position(|&filter| filter == library.filter)
            .unwrap_or(0) as isize;
        let count = LIBRARY_FILTERS.len() as isize;
        let next = LIBRARY_FILTERS[((at + by + count) % count) as usize];
        router.replace(&library_href(&library, |library| library.filter = next));
        true
    };
    use_input_action(
        Action::TabPrev,
        Bind {
            label: Some(t!("Previous tab")),
            ..Bind::default()
        },
        move || step(-1),
    );
    use_input_action(
        Action::TabNext,
        Bind {
            label: Some(t!("Next tab")),
            ..Bind::default()
        },
        move || step(1),
    );

    let heading = match &library.q {
        Some(q) => t!("Results for “{query}”", query = q),
        None => t!("Library"),
    };
    let sort_name = sorts()
        .into_iter()
        .find(|(sort, ..)| *sort == library.sort)
        .map(|(_, name, _)| name.to_owned());
    let sort_options: Vec<SelectOption> = sorts()
        .into_iter()
        .map(|(_, name, label)| SelectOption::new(name, label))
        .collect();
    let on_sort = {
        let library = library.clone();
        move |name: String| {
            if let Some((sort, ..)) = sorts().into_iter().find(|(_, id, _)| *id == name) {
                router.navigate(&library_href(&library, |library| library.sort = sort));
            }
        }
    };
    let (drop_over, mut drop_error) = use_library_drop();
    // Save as collection: the view's filter, sort, search and platform as
    // a smart collection's rules.
    let mut saving = use_signal(|| false);
    // Library-wide random game picker (#223).
    let mut picking_random = use_signal(|| false);
    // Lightweight phrase interpretation for the active search query (#221).
    let phrase_query = use_query(DataKey::Summary, move |data| {
        let q = query_sig().query;
        async move {
            match q {
                Some(text) if !text.trim().is_empty() => data.parse_phrase(&text).await,
                _ => Ok(None),
            }
        }
    });
    let understood_phrase = phrase_query
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok().cloned())
        .flatten();
    // Choosing several games for one edit (#173). Changing the filter, sort
    // or search keeps the games chosen.
    let mut selection = use_selection_provider();
    let selectable = !web && total.is_some_and(|total| total > 0);
    let choosing = selection.active();
    use_input_action(
        Action::Back,
        Bind {
            label: choosing.then(|| t!("Done selecting")),
            ..Bind::default()
        },
        move || {
            if !selection.active() {
                return false;
            }
            selection.stop();
            true
        },
    );
    let all_ids = {
        let data = use_library();
        let query = query.clone();
        let all: super::selection_bar::AllIds = std::rc::Rc::new(move || {
            let data = data.clone();
            let query = query.clone();
            Box::pin(async move {
                crate::data::change(async move { data.game_ids(&query).await }).await
            })
        });
        AllIdsProp(all)
    };
    let control = "flex items-center gap-1.5 rounded-control border border-border px-3 py-2 text-sm text-fg-muted outline-none hover:text-fg data-focus-visible:focus-ring";
    let local_only = !library.show_remote;
    let device_filter = t!("This machine only");
    let toggle_devices = library_href(&library, |library| library.show_remote = local_only);
    rsx! {
        div { "data-view": "library", "data-cs": "library-view", class: "relative flex flex-1 flex-col",
            if saving() {
                CollectionDialog {
                    preset: caskade_core::model::CollectionKind::Smart { query: smart_preset(&query) },
                    on_close: move |_| saving.set(false),
                    on_saved: move |id: String| router.navigate(&Route::Collection { id }.href()),
                }
            }
            if picking_random() {
                RandomGameDialog {
                    initial_scope: caskade_core::db::RandomGameScope::CurrentFilter,
                    filter: library.filter,
                    local_only: !library.show_remote,
                    platform: library.platform.clone(),
                    query: library.q.clone(),
                    on_close: move |_| picking_random.set(false),
                }
            }
            h1 { class: "sr-only", "{heading}" }
            if drop_over() {
                div {
                    "data-part": "drop-hint",
                    class: "pointer-events-none fixed inset-x-0 bottom-10 z-40 flex justify-center",
                    p { class: "flex items-center gap-2 rounded-full border border-accent-strong bg-surface-overlay px-5 py-2 text-sm shadow-lg",
                        Svg { icon: icons::FILE_PLUS_CORNER, class: "size-4 text-accent-alt" }
                        {t!("Drop to install into your library")}
                    }
                }
            }
            if let Some(error) = drop_error() {
                p {
                    role: "alert",
                    "data-part": "drop-error",
                    class: "mt-4 flex items-start justify-between gap-3 rounded-control border border-danger p-3 text-sm text-danger",
                    "{error}"
                    crate::ui::Button {
                        "aria-label": t!("Dismiss"),
                        class: "shrink-0",
                        on_press: move |_| drop_error.set(None),
                        Svg { icon: icons::X, class: "size-4" }
                    }
                }
            }
            div { "data-part": "toolbar", class: "mt-4 mb-4 flex flex-wrap items-center gap-2",
                if selectable {
                    crate::ui::Button {
                        "data-part": "select",
                        "aria-pressed": if choosing { "true" } else { "false" },
                        class: "flex items-center gap-1.5 rounded-control border border-border px-3 py-2 text-sm text-fg-muted outline-none data-focus-visible:focus-ring data-hovered:text-fg aria-pressed:border-accent-alt aria-pressed:text-fg",
                        on_press: move |_| if selection.active() { selection.stop() } else { selection.start() },
                        Svg { icon: icons::SQUARE_CHECK_BIG, class: "size-4" }
                        {t!(note = "Starts choosing several games in the library", "Select")}
                    }
                }
                // Install from a file, a folder or a link, receive a share,
                // or add a game by hand (#108); a game added by hand opens.
                if web {
                    AddWebGame {}
                } else {
                    crate::flows::add_game::AddGame { on_open_game: move |id: String| router.open_game(&id) }
                }
                if let Some(platform) = &library.platform {
                    div { class: "flex items-center gap-2",
                        RouteLink {
                            to: library_href(&library, |library| library.platform = None),
                            current: false,
                            "data-part": "platform-back",
                            class: control,
                            Svg { icon: icons::ARROW_LEFT, class: "size-4" }
                            {t!(note = "Goes back from one platform's games to the list of platforms", "All platforms")}
                        }
                        span {
                            "data-part": "platform",
                            title: "{platform}",
                            class: "flex items-center gap-1.5 px-1 text-sm font-semibold text-fg",
                            "{platform}"
                        }
                    }
                }
                if let Some(q) = &library.q {
                    RouteLink {
                        to: library_href(&library, |library| library.q = None),
                        current: false,
                        "data-part": "clear-search",
                        class: "flex items-center gap-1.5 rounded-full border border-accent-alt py-1 pr-2 pl-3 text-sm text-fg outline-none data-focus-visible:focus-ring",
                        {t!("Results for “{query}”", query = q)}
                        span { "aria-label": t!("Clear search"), role: "img",
                            Svg { icon: icons::X, class: "size-4" }
                        }
                    }
                }
                if library.platform.is_some() || library.q.is_some() || understood_phrase.is_some() {
                    div {
                        "data-cs": "active-filters",
                        class: "flex w-full flex-wrap items-center gap-2 pt-1 text-xs",
                        if let Some(parsed) = understood_phrase.clone() {
                            crate::ui::Button {
                                "data-part": "understood",
                                "data-spatial": "focusable",
                                class: "flex items-center gap-1.5 rounded-full border border-accent-alt bg-surface-raised px-3 py-1 text-xs text-accent-alt outline-none data-focus-visible:focus-ring",
                                on_press: {
                                    let library = library.clone();
                                    let parsed = parsed.clone();
                                    move |_| {
                                        let href = library_href(&library, |next| {
                                            if let Some(f) = parsed.filter {
                                                next.filter = f;
                                            }
                                            if let Some(ref p) = parsed.platform {
                                                next.platform = Some(p.clone());
                                            }
                                            next.q = parsed.text.clone().or_else(|| parsed.genre.clone());
                                        });
                                        router.navigate(&href);
                                    }
                                },
                                {t!("Understood as: {summary}", summary = parsed.summary)}
                            }
                        }
                        if library.platform.is_some() && library.q.is_some() {
                            RouteLink {
                                to: library_href(&library, |next| {
                                    next.platform = None;
                                    next.q = None;
                                }),
                                current: false,
                                "data-part": "clear-all",
                                class: "rounded-full border border-border px-2.5 py-1 text-xs text-fg-muted hover:text-fg",
                                {t!("Clear all")}
                            }
                        }
                    }
                }
                div { class: "ml-auto flex flex-wrap items-center gap-2",
                    if !web {
                        crate::ui::Button {
                            "data-part": "pick-random",
                            "data-spatial": "focusable",
                            class: "flex items-center gap-1.5 rounded-control border border-border px-3 py-2 text-sm text-fg-muted outline-none data-focus-visible:focus-ring data-hovered:text-fg",
                            on_press: move |_| picking_random.set(true),
                            Svg { icon: icons::REFRESH_CW, class: "size-4" }
                            {t!("Pick a game")}
                        }
                        Tooltip { text: device_filter.clone(),
                            crate::ui::Button {
                                "aria-label": device_filter,
                                "aria-pressed": if local_only { "true" } else { "false" },
                                "data-part": "this-machine-only",
                                class: "rounded-control border border-border p-2 text-fg-muted outline-none data-hovered:text-fg aria-pressed:border-accent-alt aria-pressed:text-accent-alt data-focus-visible:focus-ring",
                                on_press: move |_| router.replace(&toggle_devices),
                                Svg { icon: if local_only { icons::MONITOR } else { icons::MONITOR_SMARTPHONE }, class: "size-4" }
                            }
                        }
                    }
                    crate::ui::Button {
                        "data-part": "save-collection",
                        class: "flex items-center gap-1.5 rounded-control border border-border px-3 py-2 text-sm text-fg-muted outline-none data-focus-visible:focus-ring data-hovered:text-fg",
                        on_press: move |_| saving.set(true),
                        Svg { icon: icons::LIST_PLUS, class: "size-4" }
                        {t!("Save as collection")}
                    }
                    Select {
                        "aria-label": t!("Sort games"),
                        "data-part": "sort",
                        options: sort_options,
                        value: sort_name,
                        on_change: on_sort,
                    }
                    if !web {
                        for (mode, name) in [(Layout::Grid, "grid"), (Layout::List, "list")] {
                            RouteLink {
                                key: "{name}",
                                to: library_href(&library, |library| library.layout = mode),
                                current: mode == library.layout,
                                "aria-label": if mode == Layout::Grid { t!("grid view") } else { t!("list view") },
                                "data-part": "layout",
                                "data-selected": (mode == library.layout).then_some("true"),
                                class: "rounded-control border border-border p-2 text-fg-muted data-selected:text-accent-alt data-focus-visible:focus-ring",
                                Svg { icon: if mode == Layout::Grid { icons::GRID_2X2 } else { icons::LIST }, class: "size-4" }
                            }
                        }
                    }
                }
            }
            // A failed initial load with nothing shown says so; a refetch that
            // fails keeps the games already there.
            if let Some(error) = error {
                ErrorNotice {
                    title: t!("Couldn't load your library"),
                    summary: error.summary.clone(),
                    actions: rsx! {
                        crate::ui::Button {
                            on_press: move |_| {
                                if web {
                                    let mut mosaic_query = mosaic_query;
                                    mosaic_query.restart();
                                } else {
                                    grid_status.set(None);
                                }
                            },
                            {t!("Try again")}
                        }
                    },
                }
            } else if let Some(games) = mosaic {
                WebMosaic { games }
            } else if let Some(platforms) = platforms {
                PlatformGrid { platforms, library: library.clone() }
            } else if !web && !platforms_loading && total != Some(0) {
                VirtualLibrary {
                    query,
                    layout: library.layout,
                    letters,
                    sorting: library.clone(),
                    events: Events {
                        open: Some(EventHandler::new(move |id: String| router.open_game(&id))),
                    },
                    on_status: move |next: Result<u64, ErrorReport>| {
                        let same = match (&*grid_status.peek(), &next) {
                            (Some(Ok(a)), Ok(b)) => a == b,
                            _ => false,
                        };
                        if !same {
                            grid_status.set(Some(next));
                        }
                    },
                }
                if let Some(total) = total.filter(|&total| total > 0) {
                    SelectionBar { selection, total: total as usize, all_ids }
                }
            } else if total == Some(0) {
                Empty { library: library.clone() }
            }
        }
    }
}

/// What the library says with no games to show.
#[component]
fn Empty(library: LibraryRoute) -> Element {
    let message = if library.q.is_some() {
        t!("No games match your search in this filter.")
    } else if library.filter == GameFilter::Recent {
        t!("You haven't played anything yet.")
    } else if library.filter == GameFilter::Web {
        t!("No web games yet. Add one with Add web game.")
    } else {
        t!("No games in this filter yet.")
    };
    let all = library_href(&library, |library| library.filter = GameFilter::All);
    rsx! {
        div {
            "data-part": "empty",
            class: "flex flex-col items-center gap-2 rounded-card border border-dashed border-border py-16 text-fg-muted",
            Svg { icon: icons::SEARCH_X, class: "size-8" }
            p { "{message}" }
            if library.filter != GameFilter::All {
                RouteLink { to: all, current: false, class: "text-sm text-accent-alt", {t!("Show all games")} }
            }
        }
    }
}
