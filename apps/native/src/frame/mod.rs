//! The app's frame around every view (#96): the sidebar, the top bar with
//! the search, the page the router shows, the status bar, toasts, the
//! type-to-search overlay and the window's own title bar; a view that fails
//! shows its error in place. Console mode's shell is #107, first-run setup
//! `crate::onboarding` (#97), the account gate and menu `crate::accounts`
//! (#106), plugins' links and slots #109.

mod anatomy;
pub(crate) mod command_palette;
mod console;
mod error;
mod notifications;
pub(crate) mod power;
mod search;
#[cfg(feature = "shots")]
pub mod shot;
mod sidebar;
mod status_bar;
mod topbar;
mod type_search;
mod views;
pub mod window;

#[cfg(test)]
pub(crate) mod a11y_tests;
#[cfg(test)]
mod language_tests;
#[cfg(test)]
pub(crate) mod pad_tests;
#[cfg(test)]
pub(crate) mod tests;

use crate::router::{RouterRoot, use_router};
use crate::ui::ToastRegion;
pub use anatomy::ANATOMY;
use dioxus_native::prelude::dioxus_html::input_data::MouseButton;
use dioxus_native::prelude::*;
pub(crate) use sidebar::Brand;
pub(crate) use type_search::PageSearch;

/// The frame, holding navigation.
#[component]
pub fn Frame(
    /// The page to open on, in place of the "Open to" setting (tests).
    #[props(default)]
    start: Option<String>,
) -> Element {
    // Until the library opens (`DataRoot` mounts it again then).
    if try_consume_context::<crate::data::DataSource>().is_none() {
        return rsx! {};
    }
    rsx! {
        // Console mode or the desktop (#107), decided before anything shows.
        crate::console::ModeRoot {
        ErrorBoundary { handle_error: error::app_crash,
            RouterRoot { start,
                ToastRegion {
                    // First-run setup before the app (#97).
                    crate::onboarding::OnboardingGate {
                    // Nobody signed in: the account picker instead (#106).
                    crate::accounts::AccountGate {
                    type_search::TypeSearchRoot {
                        // Pairing, remote play and stream requests (#108).
                        crate::flows::Hosts {}
                        // A followed job's questions (#101).
                        crate::activity::JobQuestionHost {}
                        // Install requests waiting for the user (#101).
                        crate::activity::InstallIngress {}
                        // What plugins draw (#109), for every slot.
                        crate::plugins::PluginRoot {
                            // File and folder pickers: in console mode, the
                            // in-app browser (#107).
                            crate::flows::paths::PathPickerProvider {
                                in_app: crate::console::is_console(),
                                crate::game_menu::GameMenuHost {
                                    command_palette::CommandPaletteRoot {
                                        Shell {}
                                    }
                                }
                            }
                        }
                    }
                    }
                    }
                }
            }
        }
        }
    }
}

/// View (Select) switches between the shells, anywhere (#107).
#[component]
fn ModeActions() -> Element {
    let console = crate::console::is_console();
    crate::input::use_input_action(
        caskade_ui_input::Action::View,
        crate::input::Bind {
            label: Some(if console {
                caskade_ui_i18n::t!("Desktop mode")
            } else {
                caskade_ui_i18n::t!("Console mode")
            }),
            ..crate::input::Bind::default()
        },
        || {
            crate::console::toggle();
            true
        },
    );
    rsx! {}
}

#[component]
fn Shell() -> Element {
    // What a start shows the window with (#165).
    crate::launch::content_ready();
    let router = use_router();
    #[cfg(test)]
    tests::ROUTER.with(|seen| seen.set(Some(router)));
    let drag = window::use_drag();
    // Console mode swaps the shell; the routes and views stay the same.
    if crate::console::is_console() {
        return rsx! {
            ModeActions {}
            console::ConsoleShell {}
            console::GameCurtain {}
        };
    }
    rsx! {
        ModeActions {}
        div {
            "data-cs": "app-shell",
            class: "relative flex h-screen flex-col overflow-clip",
            onmounted: move |event| drag.mounted(&event),
            onmousedown: move |event: MouseEvent| {
                // A mouse's back and forward buttons go through history.
                match event.trigger_button() {
                    Some(MouseButton::Fourth) => {
                        router.back();
                    }
                    Some(MouseButton::Fifth) => {
                        router.forward();
                    }
                    _ => drag.down(&event),
                }
            },
            onmousemove: move |event| drag.moved(&event),
            onmouseup: move |_| drag.up(),
            crate::backdrop::Backdrop {}
            div { class: "flex min-h-0 flex-1",
                sidebar::Sidebar {}
                div { "data-part": "main", class: "relative flex min-w-0 flex-1 flex-col",
                    topbar::Topbar {}
                    View { padding: "px-6" }
                }
            }
            status_bar::StatusBar {}
            window::ResizeEdges {}
        }
    }
}

#[component]
fn View(padding: &'static str) -> Element {
    let path = use_router().route().path();
    rsx! {
        // Dioxus applies keys to lists. Give each page its own scroller,
        // while in-page changes such as sorting keep the page mounted.
        for path in [path] {
            main {
                key: "{path}",
                "data-cs": "view",
                "data-focus-section": "main",
                class: "min-h-0 flex-1 overflow-y-auto {padding} pb-8",
                div { class: "flex min-h-full animate-enter flex-col",
                    ErrorBoundary { handle_error: error::view_error,
                        views::Outlet {}
                    }
                }
            }
        }
    }
}

/// A menu's anchor at the pointer, for a right click inside `within`'s
/// document.
pub(crate) fn pointer_anchor(
    within: Option<&dioxus_native::NodeHandle>,
    event: &MouseEvent,
) -> crate::ui::Anchor {
    let point = event.client_coordinates();
    let (viewport_width, viewport_height) = within.map_or((0.0, 0.0), |handle| {
        let doc = handle.doc();
        let viewport = doc.viewport();
        let scale = viewport.scale_f64();
        (
            f64::from(viewport.window_size.0) / scale,
            f64::from(viewport.window_size.1) / scale,
        )
    });
    crate::ui::Anchor {
        x: point.x,
        y: point.y,
        width: 0.0,
        height: 0.0,
        viewport_height,
        viewport_width,
    }
}
