//! Personal per-account, per-game notes on the game page (#225): passwords,
//! puzzle clues, reminders, or where you left off.

use crate::ui::{Button, ButtonVariant, icons};
use caskade_ui_i18n::t;
use dioxus_native::prelude::*;

/// Inline editor for the active account's personal notes on a game.
#[component]
pub fn NotesPanel(game_id: String) -> Element {
    let data = super::data::use_page_data();
    let loaded = {
        let (data, game_id) = (data.clone(), game_id.clone());
        super::data::use_answer(caskade_ui_data::Key::Game(game_id.clone()), move || {
            (data.notes)(game_id.clone())
        })
    };
    let saved_body = loaded
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok())
        .and_then(|note| note.as_ref())
        .map(|note| note.body.clone())
        .unwrap_or_default();

    let mut editing = use_signal(|| false);
    let mut draft = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let start_edit = {
        let saved_body = saved_body.clone();
        move |_| {
            draft.set(saved_body.clone());
            error.set(None);
            editing.set(true);
        }
    };

    let save = {
        let (data, game_id) = (data.clone(), game_id.clone());
        move |_| {
            if saving() {
                return;
            }
            let body = draft();
            saving.set(true);
            error.set(None);
            let (data, game_id) = (data.clone(), game_id.clone());
            spawn(async move {
                match (data.set_notes)(game_id, body).await {
                    Ok(_) => {
                        editing.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err.summary));
                    }
                }
                saving.set(false);
            });
        }
    };

    let has_notes = !saved_body.trim().is_empty();

    rsx! {
        section {
            "data-cs": "game-notes",
            class: "mt-8",
            "aria-labelledby": "game-notes-heading",
            div { class: "flex flex-wrap items-center justify-between gap-3",
                h2 { id: "game-notes-heading", class: "font-display text-xl font-semibold",
                    {t!("Personal notes")}
                }
                if !editing() {
                    Button {
                        "data-part": "edit",
                        "data-spatial": "focusable",
                        icon: Some(icons::PENCIL),
                        on_press: start_edit,
                        if has_notes {
                            {t!("Edit notes")}
                        } else {
                            {t!("Add notes")}
                        }
                    }
                }
            }
            if editing() {
                div {
                    "data-part": "editor",
                    class: "mt-3 flex flex-col gap-3 rounded-panel border border-border bg-surface-raised p-4",
                    label { class: "flex flex-col gap-1.5 text-sm text-fg-muted",
                        span { {t!("Personal notes")} }
                        textarea {
                            class: "min-h-28 w-full rounded-control border border-border bg-surface-base px-3 py-2 text-sm text-fg outline-none focus:border-accent-alt",
                            rows: "5",
                            placeholder: "{t!(\"Passwords, puzzle clues, or where you left off…\")}",
                            value: "{draft()}",
                            oninput: move |event: FormEvent| draft.set(event.value()),
                        }
                    }
                    if let Some(msg) = error() {
                        p { role: "alert", class: "text-sm text-danger", "{msg}" }
                    }
                    div { class: "flex flex-wrap items-center justify-end gap-2",
                        Button {
                            "data-part": "discard",
                            "data-spatial": "focusable",
                            disabled: saving(),
                            on_press: move |_| {
                                editing.set(false);
                                error.set(None);
                            },
                            {t!("Discard")}
                        }
                        Button {
                            "data-part": "save",
                            "data-spatial": "focusable",
                            variant: ButtonVariant::Primary,
                            disabled: saving(),
                            on_press: save,
                            if saving() {
                                {t!("Saving…")}
                            } else {
                                {t!("Save notes")}
                            }
                        }
                    }
                }
            } else if has_notes {
                div {
                    "data-part": "body",
                    class: "mt-3 whitespace-pre-wrap rounded-panel border border-border bg-surface-raised p-4 text-sm text-fg",
                    "{saved_body}"
                }
            } else {
                p {
                    "data-part": "empty",
                    class: "mt-2 text-sm text-fg-subtle",
                    {t!("No personal notes yet. Notes follow your account across paired devices and show on the companion second screen.")}
                }
            }
        }
    }
}
