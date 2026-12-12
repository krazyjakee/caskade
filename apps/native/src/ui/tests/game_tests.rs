//! Game components.

use super::*;

#[component]
fn Games() -> Element {
    rsx! {
        InputRoot {
            GameCard {
                id: "card",
                game: card_game("g1", "Hollow Pines"),
                focus_key: "game-g1",
                "data-index": "0",
                "data-focus-default": "true",
                on_open: |_| did("open card"),
                on_focus: |_| did("focus card"),
            }
            GameCard {
                id: "store",
                game: CardGame { stores: Some(2), size_bytes: Some(4_200_000_000), status: GameStatus::Available, ..card_game("g2", "Tidewater") },
                variant: CardVariant::Store,
            }
            GameCard { id: "chosen", game: card_game("g3", "Moss & Iron"), selected: Some(true) }
            GameRow { id: "row", game: card_game("g4", "Glasswing"), on_open: |_| did("open row") }
        }
    }
}

fn games() -> Element {
    rsx! { Games {} }
}

fn narrow_card() -> Element {
    rsx! {
        style { {include_str!("../../../assets/app.css")} }
        InputRoot {
            div { style: "width: 144px; height: 296px;",
                GameCard {
                    id: "restricted",
                    game: CardGame {
                        admin_pin_needed: true,
                        storage_unavailable: true,
                        ..card_game("g5", "Glasswing")
                    },
                    selected: Some(true),
                }
            }
        }
    }
}

#[test]
fn simultaneous_card_badges_fit_above_the_title() {
    let _one = one_window();
    check_badges(Window::open(narrow_card));
    check_badges(Window::open(|| {
        rsx! {
            style { "html {{ --cs-ui-scale: 1.25; }}" }
            {narrow_card()}
        }
    }));
}

fn check_badges(window: Window) {
    let doc = window.doc.inner.borrow();
    let rect = |name: &str, value: &str| {
        let mut found = None;
        doc.visit(|id, node| {
            if node.attr(LocalName::from(name)) == Some(value) {
                found = doc.get_client_bounding_rect(id);
            }
        });
        found.unwrap_or_else(|| panic!("missing {name}={value}"))
    };
    let card = rect("id", "restricted");
    let select = rect("data-part", "select");
    let favourite = rect("data-part", "favorite");
    let pin = rect("data-age-lock", "true");
    let warning = rect("data-part", "storage-availability");
    let title = rect("data-part", "title");
    for (name, item) in [
        ("select", &select),
        ("favourite", &favourite),
        ("pin", &pin),
        ("warning", &warning),
    ] {
        assert!(item.width > 0.0 && item.height > 0.0);
        assert!(
            item.x >= card.x && item.x + item.width <= card.x + card.width,
            "{name} at {} + {} exceeds card at {} + {}",
            item.x,
            item.width,
            card.x,
            card.width
        );
    }
    assert!(select.x + select.width <= favourite.x);
    assert!(select.y + select.height <= pin.y);
    assert!(favourite.y + favourite.height <= pin.y);
    assert!(pin.y + pin.height <= warning.y);
    assert!(warning.y + warning.height <= title.y);
    assert_eq!(
        window.attr("restricted", "aria-label").as_deref(),
        Some("Glasswing")
    );
}

#[test]
fn a_game_card_opens_by_mouse_enter_and_a_pad_and_reports_focus() {
    let _one = one_window();
    let mut window = Window::open(games);
    assert_eq!(window.attr("card", "data-index").as_deref(), Some("0"));
    assert_eq!(
        window.attr("card", "data-focus-key").as_deref(),
        Some("game-g1")
    );
    assert_eq!(window.attr("card", "data-cs").as_deref(), Some("game-card"));
    assert_eq!(
        window.attr("card", "data-variant").as_deref(),
        Some("library")
    );
    // The input layer puts focus on a clicked control after the click.
    window.click("card");
    assert_eq!(take_done(), ["open card", "focus card"]);
    window.key(ENTER);
    assert_eq!(take_done(), ["open card"]);
    window.pad(Action::Confirm);
    assert_eq!(take_done(), ["open card"]);
    window.click("row");
    assert_eq!(take_done(), ["open row"]);
    window.key(ENTER);
    window.pad(Action::Confirm);
    assert_eq!(take_done(), ["open row", "open row"]);
}

#[test]
fn game_cards_and_rows_as_a_screen_reader_hears_them() {
    let _one = one_window();
    let window = Window::open(games);
    let card = window.heard("card");
    assert!(
        card.starts_with("Link \"Hollow Pines\" [focus click]"),
        "{card}"
    );
    assert!(card.contains("Image \"Favorite\""), "{card}");
    assert_eq!(
        window.attr("chosen", "data-selected").as_deref(),
        Some("true")
    );
    assert_eq!(
        window.attr("chosen", "aria-pressed").as_deref(),
        Some("true")
    );
    let store = window.heard("store");
    assert!(
        store.contains("Available to Buy") && store.contains("2 stores"),
        "{store}"
    );
    let row = window.heard("row");
    assert!(row.starts_with("Link \"Glasswing\""), "{row}");
}
