//! The OS's dialogs (#88): questions with buttons, and file and folder
//! pickers. On Linux they're GTK's, on the tray's GTK thread (GTK lives on
//! one thread, and winit doesn't run it); elsewhere rfd's (the native
//! Windows and macOS dialogs). Every call blocks until the user answers;
//! call it off the window's thread once the event loop runs.

use std::path::PathBuf;

/// Asks `text` with `buttons` (the first is the default), shown as an
/// error; the index of the one pressed, `None` when the dialog was closed
/// or can't show.
pub fn ask(title: &str, text: &str, buttons: &[String]) -> Option<usize> {
    platform::ask(title, text, buttons)
}

/// Picks one file, of `filter` (a name and its extensions) when given.
pub fn pick_file(title: &str, filter: Option<(&str, &[&str])>) -> Option<PathBuf> {
    platform::pick(title, filter, Pick::File, None)
        .into_iter()
        .next()
}

/// Pick a folder without a preferred starting directory.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    pick_at(title, true, &[], None)
}

/// Picks any number of files.
pub fn pick_files(title: &str) -> Vec<PathBuf> {
    platform::pick(title, None, Pick::Files, None)
}

/// Use an existing directory, falling back to the dialog default when a
/// remembered location is unavailable.
pub fn pick_at(
    title: &str,
    folder: bool,
    extensions: &[String],
    start: Option<String>,
) -> Option<PathBuf> {
    let directory = start.map(PathBuf::from).and_then(|mut path| {
        if path.is_file() {
            path.pop();
        }
        path.is_dir().then_some(path)
    });
    let extensions: Vec<_> = extensions.iter().map(String::as_str).collect();
    let filter = (!folder && !extensions.is_empty()).then_some((title, extensions.as_slice()));
    platform::pick(
        title,
        filter,
        if folder { Pick::Folder } else { Pick::File },
        directory,
    )
    .into_iter()
    .next()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    File,
    Files,
    Folder,
}

/// The install picker the views use (`caskade_app::commands::install`):
/// these dialogs, off the async runtime's workers.
pub fn install_picker() -> caskade_app::commands::install_picker::InstallPicker {
    use std::sync::Arc;
    fn utf8(path: PathBuf) -> Result<String, String> {
        path.into_os_string()
            .into_string()
            .map_err(|_| caskade_core::tr!("selected path is not UTF-8"))
    }
    caskade_app::commands::install_picker::InstallPicker {
        files: Arc::new(|| {
            Box::pin(async {
                caskade_app::runtime::spawn_blocking(|| {
                    pick_files(&caskade_core::tr!("Choose games to install"))
                        .into_iter()
                        .map(utf8)
                        .collect()
                })
                .await
                .map_err(|error| error.to_string())?
            })
        }),
        folder: Arc::new(|| {
            Box::pin(async {
                caskade_app::runtime::spawn_blocking(|| {
                    pick_folder(&caskade_core::tr!("Choose game folder to install"))
                        .map(utf8)
                        .transpose()
                })
                .await
                .map_err(|error| error.to_string())?
            })
        }),
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::Pick;
    use gtk::prelude::*;
    use std::path::PathBuf;

    pub fn ask(title: &str, text: &str, buttons: &[String]) -> Option<usize> {
        let (title, text, buttons) = (title.to_owned(), text.to_owned(), buttons.to_vec());
        crate::tray::on_gtk(move || {
            let dialog = gtk::MessageDialog::new(
                None::<&gtk::Window>,
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Error,
                gtk::ButtonsType::None,
                &text,
            );
            dialog.set_title(&title);
            for (index, label) in buttons.iter().enumerate() {
                dialog.add_button(label, gtk::ResponseType::Other(index as u16));
            }
            dialog.set_default_response(gtk::ResponseType::Other(0));
            let response = dialog.run();
            dialog.close();
            match response {
                gtk::ResponseType::Other(index) => Some(usize::from(index)),
                _ => None,
            }
        })
        .flatten()
    }

    pub fn pick(
        title: &str,
        filter: Option<(&str, &[&str])>,
        pick: Pick,
        directory: Option<PathBuf>,
    ) -> Vec<PathBuf> {
        let title = title.to_owned();
        let filter = filter.map(|(name, extensions)| {
            (
                name.to_owned(),
                extensions
                    .iter()
                    .map(|extension| format!("*.{extension}"))
                    .collect::<Vec<_>>(),
            )
        });
        crate::tray::on_gtk(move || {
            let action = match pick {
                Pick::File | Pick::Files => gtk::FileChooserAction::Open,
                Pick::Folder => gtk::FileChooserAction::SelectFolder,
            };
            let accept = caskade_core::tr!("Open");
            let cancel = caskade_core::tr!("Cancel");
            let dialog = gtk::FileChooserNative::new(
                Some(&title),
                None::<&gtk::Window>,
                action,
                Some(&accept),
                Some(&cancel),
            );
            if let Some(dir) = directory {
                dialog.set_current_folder(dir);
            }
            dialog.set_select_multiple(pick == Pick::Files);
            if let Some((name, patterns)) = &filter {
                let gtk_filter = gtk::FileFilter::new();
                gtk_filter.set_name(Some(name));
                for pattern in patterns {
                    gtk_filter.add_pattern(pattern);
                }
                dialog.add_filter(gtk_filter);
            }
            let chosen = if dialog.run() == gtk::ResponseType::Accept {
                dialog.filenames()
            } else {
                Vec::new()
            };
            dialog.destroy();
            chosen
        })
        .unwrap_or_default()
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::Pick;
    use std::path::PathBuf;

    pub fn ask(title: &str, text: &str, buttons: &[String]) -> Option<usize> {
        let buttons_rfd = match buttons {
            [only] => rfd::MessageButtons::OkCustom(only.clone()),
            [first, second] => rfd::MessageButtons::OkCancelCustom(first.clone(), second.clone()),
            [first, second, third, ..] => {
                rfd::MessageButtons::YesNoCancelCustom(first.clone(), second.clone(), third.clone())
            }
            [] => rfd::MessageButtons::Ok,
        };
        let answer = rfd::MessageDialog::new()
            .set_title(title)
            .set_description(text)
            .set_level(rfd::MessageLevel::Error)
            .set_buttons(buttons_rfd)
            .show();
        match answer {
            rfd::MessageDialogResult::Custom(label) => {
                buttons.iter().position(|button| *button == label)
            }
            rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Yes => Some(0),
            _ => None,
        }
    }

    pub fn pick(
        title: &str,
        filter: Option<(&str, &[&str])>,
        pick: Pick,
        directory: Option<PathBuf>,
    ) -> Vec<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(dir) = directory {
            dialog = dialog.set_directory(dir);
        }
        if let Some((name, extensions)) = filter {
            dialog = dialog.add_filter(name, extensions);
        }
        match pick {
            Pick::File => dialog.pick_file().into_iter().collect(),
            Pick::Files => dialog.pick_files().unwrap_or_default(),
            Pick::Folder => dialog.pick_folder().into_iter().collect(),
        }
    }
}
