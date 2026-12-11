//! Controls at a glance (#215) & visual controller mapping (#214) on the game page:
//! renders the game's original controller diagram with per-button labels, combos,
//! a full-screen card view, and per-game RetroArch button remapping.

use crate::ui::{Button, ButtonVariant, Dialog, Select, SelectOption, TextField, icons};
use caskade_core::emulation::{
    ControlBinding, ControlCombo, ControllerRemap, GameControls, PadLayout, RETROPAD_BUTTONS,
};
use caskade_ui_i18n::t;
use dioxus_native::prelude::*;
use std::collections::BTreeMap;

#[component]
pub fn ControlsPanel(game_id: String, platform: String) -> Element {
    let data = super::data::use_page_data();
    let default_layout = PadLayout::for_platform(&platform);

    let loaded_controls = {
        let (data, game_id) = (data.clone(), game_id.clone());
        super::data::use_answer(caskade_ui_data::Key::Game(game_id.clone()), move || {
            (data.controls)(game_id.clone())
        })
    };
    let loaded_remap = {
        let (data, game_id) = (data.clone(), game_id.clone());
        super::data::use_answer(caskade_ui_data::Key::Game(game_id.clone()), move || {
            (data.remap)(ControllerRemap::game_key(&game_id))
        })
    };

    let current_controls = loaded_controls
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok())
        .and_then(|c| c.clone())
        .unwrap_or(GameControls {
            layout: default_layout,
            buttons: Vec::new(),
            combos: Vec::new(),
        });
    let current_remap = loaded_remap
        .read()
        .as_ref()
        .and_then(|res| res.as_ref().ok())
        .and_then(|r| r.clone());

    let mut editing = use_signal(|| false);
    let mut remapping = use_signal(|| false);
    let mut fullscreen = use_signal(|| false);
    let mut draft_buttons = use_signal(BTreeMap::<String, String>::new);
    let mut draft_combos = use_signal(Vec::<ControlCombo>::new);
    let mut new_combo_seq = use_signal(String::new);
    let mut new_combo_desc = use_signal(String::new);
    let mut draft_remap = use_signal(BTreeMap::<String, String>::new);
    let mut active_btn = use_signal(|| None::<String>);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let diagram_buttons = current_controls.layout.buttons();
    let label_map: BTreeMap<String, String> = current_controls
        .buttons
        .iter()
        .map(|b| (b.button.clone(), b.label.clone()))
        .collect();
    let remap_map: BTreeMap<String, String> = current_remap
        .as_ref()
        .map(|r| r.mappings.clone())
        .unwrap_or_default();

    let start_edit = {
        let label_map = label_map.clone();
        let combos = current_controls.combos.clone();
        move |_| {
            draft_buttons.set(label_map.clone());
            draft_combos.set(combos.clone());
            new_combo_seq.set(String::new());
            new_combo_desc.set(String::new());
            error.set(None);
            remapping.set(false);
            editing.set(true);
        }
    };

    let start_remap = {
        let remap_map = remap_map.clone();
        move |_| {
            draft_remap.set(remap_map.clone());
            active_btn.set(None);
            error.set(None);
            editing.set(false);
            remapping.set(true);
        }
    };

    let save_controls = {
        let (data, game_id) = (data.clone(), game_id.clone());
        let layout = current_controls.layout;
        move |_| {
            if saving() {
                return;
            }
            saving.set(true);
            error.set(None);
            let buttons: Vec<ControlBinding> = draft_buttons()
                .into_iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(button, label)| ControlBinding {
                    button,
                    label: label.trim().to_owned(),
                })
                .collect();
            let controls = GameControls {
                layout,
                buttons,
                combos: draft_combos(),
            };
            let (data, game_id) = (data.clone(), game_id.clone());
            spawn(async move {
                match (data.set_controls)(game_id, controls).await {
                    Ok(_) => editing.set(false),
                    Err(err) => error.set(Some(err.summary)),
                }
                saving.set(false);
            });
        }
    };

    let save_remap = {
        let (data, game_id, platform) = (data.clone(), game_id.clone(), platform.clone());
        move |_| {
            if saving() {
                return;
            }
            saving.set(true);
            error.set(None);
            let remap = ControllerRemap {
                scope_key: ControllerRemap::game_key(&game_id),
                platform_id: platform.clone(),
                game_id: Some(game_id.clone()),
                mappings: draft_remap(),
            };
            let data = data.clone();
            spawn(async move {
                match (data.set_remap)(remap).await {
                    Ok(_) => remapping.set(false),
                    Err(err) => error.set(Some(err.summary)),
                }
                saving.set(false);
            });
        }
    };

    let reset_remap = {
        let (data, game_id) = (data.clone(), game_id.clone());
        move |_| {
            let (data, key) = (data.clone(), ControllerRemap::game_key(&game_id));
            spawn(async move {
                let _ = (data.reset_remap)(key).await;
                remapping.set(false);
            });
        }
    };

    let has_controls = !current_controls.is_empty();
    let retropad_options: Vec<SelectOption> = RETROPAD_BUTTONS
        .iter()
        .map(|(name, _)| SelectOption::new(*name, name.to_ascii_uppercase()))
        .collect();

    rsx! {
        section {
            "data-cs": "game-controls",
            class: "mt-8",
            "aria-labelledby": "game-controls-heading",
            div { class: "flex flex-wrap items-center justify-between gap-3",
                h2 { id: "game-controls-heading", class: "font-display text-xl font-semibold",
                    {t!("Controls & mapping")}
                }
                div { class: "flex flex-wrap items-center gap-2",
                    if has_controls {
                        Button {
                            "data-part": "fullscreen",
                            "data-spatial": "focusable",
                            on_press: move |_| fullscreen.set(true),
                            {t!("Full screen")}
                        }
                    }
                    Button {
                        "data-part": "edit",
                        "data-spatial": "focusable",
                        icon: Some(icons::PENCIL),
                        on_press: start_edit,
                        if has_controls {
                            {t!("Edit controls")}
                        } else {
                            {t!("Write controls")}
                        }
                    }
                    Button {
                        "data-part": "remap",
                        "data-spatial": "focusable",
                        on_press: start_remap,
                        {t!("Map buttons")}
                    }
                }
            }

            if fullscreen() {
                Dialog {
                    title: t!("Controls at a glance"),
                    on_close: move |_| fullscreen.set(false),
                    class: "max-w-2xl",
                    div { class: "flex w-full flex-col gap-4",
                        PadDiagram {
                            buttons: diagram_buttons,
                            labels: label_map.clone(),
                            remaps: remap_map.clone(),
                            highlighted: None,
                        }
                        if !current_controls.combos.is_empty() {
                            ul { class: "flex flex-col gap-2",
                                for combo in &current_controls.combos {
                                    li { class: "flex items-center justify-between gap-3 rounded-control border border-border bg-surface-raised px-3 py-2 text-sm",
                                        span { class: "font-mono text-xs text-accent-alt", "{combo.sequence}" }
                                        span { class: "text-fg", "{combo.description}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if editing() {
                div {
                    "data-part": "editor",
                    class: "mt-3 flex flex-col gap-4 rounded-panel border border-border bg-surface-raised p-4",
                    PadDiagram {
                        buttons: diagram_buttons,
                        labels: draft_buttons(),
                        remaps: remap_map.clone(),
                        highlighted: active_btn(),
                    }
                    div { class: "grid grid-cols-[repeat(auto-fit,minmax(13rem,1fr))] gap-3",
                        for btn in diagram_buttons {
                            {
                                let btn_id = btn.id.to_owned();
                                let cur = draft_buttons().get(&btn_id).cloned().unwrap_or_default();
                                rsx! {
                                    TextField {
                                        key: "{btn.id}",
                                        label: Some(btn.label.to_owned()),
                                        value: cur,
                                        placeholder: Some(t!("Action for {button}…", button = btn.label)),
                                        on_input: move |val: String| {
                                            active_btn.set(Some(btn_id.clone()));
                                            draft_buttons.write().insert(btn_id.clone(), val);
                                        },
                                    }
                                }
                            }
                        }
                    }
                    div { class: "flex flex-wrap items-end gap-2 border-t border-border pt-3",
                        div { class: "min-w-[10rem] flex-1",
                            TextField {
                                label: Some(t!("Combo sequence")),
                                value: new_combo_seq(),
                                placeholder: Some(t!("e.g. Hold Y + B")),
                                on_input: move |v: String| new_combo_seq.set(v),
                            }
                        }
                        div { class: "min-w-[12rem] flex-1",
                            TextField {
                                label: Some(t!("What it does")),
                                value: new_combo_desc(),
                                placeholder: Some(t!("e.g. Running jump")),
                                on_input: move |v: String| new_combo_desc.set(v),
                            }
                        }
                        Button {
                            "data-spatial": "focusable",
                            on_press: move |_| {
                                let seq = new_combo_seq().trim().to_owned();
                                let desc = new_combo_desc().trim().to_owned();
                                if !seq.is_empty() && !desc.is_empty() {
                                    draft_combos.write().push(ControlCombo {
                                        sequence: seq,
                                        description: desc,
                                    });
                                    new_combo_seq.set(String::new());
                                    new_combo_desc.set(String::new());
                                }
                            },
                            {t!("Add combo")}
                        }
                    }
                    if let Some(msg) = error() {
                        p { role: "alert", class: "text-sm text-danger", "{msg}" }
                    }
                    div { class: "flex justify-end gap-2",
                        Button {
                            "data-spatial": "focusable",
                            on_press: move |_| editing.set(false),
                            {t!("Discard")}
                        }
                        Button {
                            "data-spatial": "focusable",
                            variant: ButtonVariant::Primary,
                            disabled: saving(),
                            on_press: save_controls,
                            {t!("Save controls")}
                        }
                    }
                }
            } else if remapping() {
                div {
                    "data-part": "remap-editor",
                    class: "mt-3 flex flex-col gap-4 rounded-panel border border-border bg-surface-raised p-4",
                    p { class: "text-xs text-fg-muted",
                        {t!("Assign your physical RetroPad buttons for this game. Written as a per-game RetroArch remap.")}
                    }
                    PadDiagram {
                        buttons: diagram_buttons,
                        labels: label_map.clone(),
                        remaps: draft_remap(),
                        highlighted: active_btn(),
                    }
                    div { class: "grid grid-cols-[repeat(auto-fit,minmax(12rem,1fr))] gap-3",
                        for btn in diagram_buttons {
                            {
                                let btn_id = btn.id.to_owned();
                                let val = draft_remap().get(&btn_id).cloned();
                                rsx! {
                                    Select {
                                        key: "rmp-{btn.id}",
                                        label: btn.label.to_owned(),
                                        value: val,
                                        options: retropad_options.clone(),
                                        on_change: move |phys: String| {
                                            active_btn.set(Some(btn_id.clone()));
                                            draft_remap.write().insert(btn_id.clone(), phys);
                                        },
                                    }
                                }
                            }
                        }
                    }
                    if let Some(msg) = error() {
                        p { role: "alert", class: "text-sm text-danger", "{msg}" }
                    }
                    div { class: "flex flex-wrap items-center justify-between gap-2",
                        Button {
                            "data-spatial": "focusable",
                            on_press: reset_remap,
                            {t!("Use system defaults")}
                        }
                        div { class: "flex gap-2",
                            Button {
                                "data-spatial": "focusable",
                                on_press: move |_| remapping.set(false),
                                {t!("Discard")}
                            }
                            Button {
                                "data-spatial": "focusable",
                                variant: ButtonVariant::Primary,
                                disabled: saving(),
                                on_press: save_remap,
                                {t!("Save mapping")}
                            }
                        }
                    }
                }
            } else if has_controls || !remap_map.is_empty() {
                div {
                    "data-part": "summary",
                    class: "mt-3 flex flex-col gap-3 rounded-panel border border-border bg-surface-raised p-4",
                    PadDiagram {
                        buttons: diagram_buttons,
                        labels: label_map,
                        remaps: remap_map,
                        highlighted: None,
                    }
                    if !current_controls.combos.is_empty() {
                        ul { class: "flex flex-col gap-1.5",
                            for combo in &current_controls.combos {
                                li { class: "flex items-center justify-between gap-3 text-sm",
                                    span { class: "font-mono text-xs text-accent-alt", "{combo.sequence}" }
                                    span { class: "text-fg-muted", "{combo.description}" }
                                }
                            }
                        }
                    }
                }
            } else {
                p {
                    "data-part": "empty",
                    class: "mt-2 text-sm text-fg-subtle",
                    {t!("Record what each button does or customise this game's RetroPad mapping.")}
                }
            }
        }
    }
}

/// Token-styled visual button grid representing the system's original pad layout.
#[component]
fn PadDiagram(
    buttons: &'static [caskade_core::emulation::DiagramButton],
    labels: BTreeMap<String, String>,
    remaps: BTreeMap<String, String>,
    highlighted: Option<String>,
) -> Element {
    rsx! {
        div {
            "data-part": "diagram",
            class: "grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-2",
            for btn in buttons {
                {
                    let action = labels.get(btn.id).cloned();
                    let remap = remaps.get(btn.id).cloned();
                    let active = highlighted.as_deref() == Some(btn.id);
                    rsx! {
                        div {
                            key: "diag-{btn.id}",
                            "data-part": "button-cell",
                            "data-selected": if active { "true" } else { "false" },
                            class: "flex flex-col gap-0.5 rounded-control border border-border bg-surface-base px-3 py-2 data-selected:border-accent-alt",
                            div { class: "flex items-center justify-between gap-2",
                                span { class: "font-mono text-xs font-semibold text-fg", "{btn.label}" }
                                if let Some(phys) = remap {
                                    span { class: "rounded-full border border-accent px-1.5 py-0.5 font-mono text-[10px] text-accent-alt",
                                        "{phys.to_ascii_uppercase()}"
                                    }
                                }
                            }
                            if let Some(text) = action {
                                span { class: "truncate text-xs text-fg-muted", "{text}" }
                            }
                        }
                    }
                }
            }
        }
    }
}
