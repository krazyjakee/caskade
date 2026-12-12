//! Caskade's own updates (#88): the release feed (`latest.json` on GitHub
//! releases, `app_update::ENDPOINT`) verified against the bundled minisign
//! public key. A release is taken only when it's newer, its bundle's
//! signature verifies against the key, and the version the signature carries
//! is the announced one.
//!
//! What a copy installs depends on how it was installed ([`Bundle`]): an
//! AppImage replaces itself, a deb goes over this one through one polkit
//! prompt (`app_update::deb`), the NSIS installer runs passively and
//! restarts Caskade, and the macOS app is swapped in place. A copy that
//! isn't one of those (a development build) says why it can't update.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::Deserialize;

/// The release feed's own size limit: `latest.json` is a few lines.
const FEED_LIMIT: usize = 1024 * 1024;
/// A bundle's: Caskade is a few hundred megabytes at most.
const BUNDLE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// The key Caskade's releases are signed with, shared with release tooling.
pub fn public_key() -> Option<String> {
    Some(include_str!("../updater.pub").trim().to_owned())
}

/// How this copy of Caskade was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bundle {
    AppImage,
    Deb,
    Nsis,
    App,
}

impl Bundle {
    /// This copy's, from where it runs; `None` for a development build.
    pub fn of_this_copy() -> Option<Self> {
        Self::of(&std::env::current_exe().ok()?, |name| {
            std::env::var_os(name)
        })
    }

    /// The bundle executable `exe` runs from, with the environment read
    /// through `var`.
    fn of(exe: &Path, var: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        if cfg!(target_os = "linux") && appimage(exe, var).is_some() {
            return Some(Self::AppImage);
        }
        if cfg!(target_os = "linux") && exe.starts_with("/usr/bin") {
            return Some(Self::Deb);
        }
        if cfg!(windows) && exe.with_file_name("uninstall.exe").is_file() {
            return Some(Self::Nsis);
        }
        if cfg!(target_os = "macos") && exe.to_string_lossy().contains(".app/Contents/MacOS/") {
            return Some(Self::App);
        }
        None
    }

    /// The feed's keys for this bundle on this machine, the most specific
    /// first.
    pub fn platforms(self) -> Vec<String> {
        let (os, arch) = (
            match std::env::consts::OS {
                "macos" => "darwin",
                other => other,
            },
            std::env::consts::ARCH,
        );
        let kind = match self {
            Self::AppImage => "appimage",
            Self::Deb => "deb",
            Self::Nsis => "nsis",
            Self::App => "app",
        };
        let mut keys = vec![format!("{os}-{arch}-{kind}")];
        // The plain key is the AppImage on Linux, NSIS on Windows, the app on
        // macOS; a deb has only its own.
        if self != Self::Deb {
            keys.push(format!("{os}-{arch}"));
        }
        keys
    }
}

#[derive(Debug, Deserialize)]
struct Feed {
    version: String,
    notes: Option<String>,
    pub_date: Option<String>,
    platforms: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Deserialize)]
struct Entry {
    signature: String,
    url: String,
}

/// A newer release, for this bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub url: String,
    /// The bundle's signature, as the feed has it (base64 of minisign's).
    pub signature: String,
}

fn client() -> Result<reqwest::Client, String> {
    caskade_core::http::client().map_err(|error| error.to_string())
}

/// The release the feed at `endpoint` offers this bundle, when it's newer
/// than `current`.
pub async fn find(
    endpoint: &str,
    current: &str,
    bundle: Bundle,
) -> Result<Option<Release>, String> {
    let mut response = client()?
        .get(endpoint)
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| caskade_core::tr!("Couldn't check for updates: {error}", error = error))?;
    let bytes = caskade_core::http::read_bounded(&mut response, FEED_LIMIT)
        .await
        .map_err(|error| match error {
            caskade_core::http::ReadBodyError::Net(error) => error.to_string(),
            caskade_core::http::ReadBodyError::TooLarge => {
                caskade_core::tr!("The download is larger than expected.")
            }
        })?;
    let feed: Feed = serde_json::from_slice(&bytes).map_err(|error| {
        caskade_core::tr!("The update feed isn't readable: {error}", error = error)
    })?;
    let newer = match (
        semver::Version::parse(feed.version.trim_start_matches('v')),
        semver::Version::parse(current.trim_start_matches('v')),
    ) {
        (Ok(offered), Ok(current)) => offered > current,
        _ => {
            return Err(caskade_core::tr!(
                "The update feed's version isn't readable."
            ));
        }
    };
    if !newer {
        return Ok(None);
    }
    let Some(entry) = bundle
        .platforms()
        .iter()
        .find_map(|key| feed.platforms.get(key))
        .cloned()
    else {
        return Err(caskade_core::tr!(
            "The new version has no download for this system yet."
        ));
    };
    Ok(Some(Release {
        version: feed.version,
        notes: feed.notes.filter(|notes| !notes.trim().is_empty()),
        date: feed.pub_date,
        url: entry.url,
        signature: entry.signature,
    }))
}

/// Downloads `release`'s bundle, telling `progress` the bytes so far and
/// the total when known, and verifies it against `public_key`.
pub async fn download(
    release: &Release,
    public_key: &str,
    timeout: Duration,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let response = client()?
        .get(&release.url)
        .timeout(timeout)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| {
            caskade_core::tr!("Couldn't download the update: {error}", error = error)
        })?;
    let total = response.content_length();
    if total.is_some_and(|length| length > BUNDLE_LIMIT) {
        return Err(caskade_core::tr!("The download is larger than expected."));
    }
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        caskade_core::tr!("Couldn't download the update: {error}", error = error)
    })? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > BUNDLE_LIMIT {
            return Err(caskade_core::tr!("The download is larger than expected."));
        }
        progress(bytes.len() as u64, total);
    }
    verify(&bytes, &release.signature, public_key, &release.version)?;
    Ok(bytes)
}

fn base64_text(text: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

/// Whether `bytes` are what `signature` (the feed's, base64) signs with
/// `public_key` (base64 of minisign's public key), for `version`.
pub fn verify(
    bytes: &[u8],
    signature: &str,
    public_key: &str,
    version: &str,
) -> Result<(), String> {
    let refused =
        |why: String| caskade_core::tr!("The update's signature doesn't match: {why}", why = why);
    let key = minisign_verify::PublicKey::decode(&base64_text(public_key).map_err(refused)?)
        .map_err(|error| refused(error.to_string()))?;
    let signature = minisign_verify::Signature::decode(&base64_text(signature).map_err(refused)?)
        .map_err(|error| refused(error.to_string()))?;
    key.verify(bytes, &signature, false)
        .map_err(|error| refused(error.to_string()))?;
    // Only now is the trusted comment trusted: the global signature covers
    // it. A signature for another version, or for none (every release since
    // 0.1.1 names its own, #151), may be a replayed old release.
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    match signed {
        Some(signed) if signed.trim_start_matches('v') == version.trim_start_matches('v') => Ok(()),
        Some(signed) => Err(refused(format!("it's for version {signed}"))),
        None => Err(refused(caskade_core::tr!("it names no version"))),
    }
}

/// Installs a verified `bundle` download. The AppImage and the macOS app are
/// replaced in place (the new version runs after a restart); the deb is
/// installed over this one; NSIS's installer is started passively and
/// restarts Caskade itself, so the caller exits.
pub fn install(bundle: Bundle, bytes: &[u8], version: &str) -> Result<(), String> {
    match bundle {
        Bundle::AppImage => {
            let target = std::env::current_exe()
                .ok()
                .and_then(|exe| appimage(&exe, |name| std::env::var_os(name)))
                .ok_or_else(|| caskade_core::tr!("This copy isn't an AppImage."))?;
            replace_appimage(&target, bytes)
        }
        #[cfg(target_os = "linux")]
        Bundle::Deb => crate::commands::app_update::deb::install(bytes, version),
        Bundle::Nsis => run_installer(bytes),
        Bundle::App => replace_app(bytes),
        #[cfg(not(target_os = "linux"))]
        Bundle::Deb => {
            let _ = version;
            Err(caskade_core::tr!("This copy can't install a deb."))
        }
    }
}

/// The AppImage file executable `exe` runs from, with the environment read
/// through `var`. An `APPIMAGE` another AppImage passed down names that one,
/// not Caskade (`caskade_core::program`).
fn appimage(exe: &Path, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let program = caskade_core::program::from(exe.to_path_buf(), var);
    (program != exe).then_some(program)
}

/// Replaces the AppImage at `target` with `bytes`, keeping its mode; the
/// running one keeps going from its mount.
pub fn replace_appimage(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(b"\x7fELF") {
        return Err(caskade_core::tr!("The update isn't an AppImage."));
    }
    use std::io::Write;
    let mut partial = tempfile::NamedTempFile::new_in(target.parent().unwrap_or(Path::new(".")))
        .map_err(|error| error.to_string())?;
    partial
        .write_all(bytes)
        .map_err(|error| error.to_string())?;
    partial
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(target)
            .map(|metadata| metadata.permissions().mode())
            .unwrap_or(0o755);
        partial
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(mode | 0o111))
            .map_err(|error| error.to_string())?;
    }
    partial
        .persist(target)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Delete only the known installer file in our own private staging directories.
/// A still-running installer may be locked until a later launch.
#[cfg(any(windows, test))]
pub fn cleanup_installers(cache: &Path) {
    let Ok(entries) = std::fs::read_dir(cache.join("app-updates")) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with("nsis-")
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            let _ = std::fs::remove_file(entry.path().join("caskade-setup.exe"));
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}

/// Windows: starts the NSIS installer passively (`/P`) as an update
/// (`/UPDATE`); it closes Caskade and starts the new version.
fn run_installer(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(b"MZ") {
        return Err(caskade_core::tr!("The update isn't an installer."));
    }
    let cache = caskade_core::AppPaths::standard()
        .map_err(|error| error.to_string())?
        .cache;
    stage_installer(&cache, bytes, |installer| {
        std::process::Command::new(installer)
            .args(["/P", "/UPDATE", "/R"])
            .spawn()
            .map(|_| ())
    })
}

fn stage_installer(
    cache: &Path,
    bytes: &[u8],
    start: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let root = cache.join("app-updates");
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let folder = tempfile::Builder::new()
        .prefix("nsis-")
        .tempdir_in(root)
        .map_err(|error| error.to_string())?;
    let installer = folder.path().join("caskade-setup.exe");
    std::fs::write(&installer, bytes).map_err(|error| error.to_string())?;
    start(&installer).map_err(|error| error.to_string())?;
    // The new version cleans up after NSIS has finished reading the file.
    let _ = folder.keep();
    Ok(())
}

#[cfg(target_os = "macos")]
fn app_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    exe.ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .map(Path::to_owned)
        .ok_or_else(|| caskade_core::tr!("This copy isn't in an app bundle."))
}

/// Check the actual staging operation before offering an archive download.
/// This also catches translocated apps and read-only disk images.
#[cfg(target_os = "macos")]
pub fn can_replace_app() -> bool {
    app_path()
        .ok()
        .as_deref()
        .and_then(Path::parent)
        .is_some_and(|parent| tempfile::tempdir_in(parent).is_ok())
}

/// macOS: unpacks the new `Caskade.app` (a `.app.tar.gz`) beside this one
/// and swaps it in.
#[cfg(target_os = "macos")]
fn replace_app(bytes: &[u8]) -> Result<(), String> {
    swap_app(&app_path()?, |staging| {
        tar::Archive::new(flate2::read::GzDecoder::new(bytes)).unpack(staging)
    })
}

#[cfg(any(target_os = "macos", test))]
fn swap_app(app: &Path, unpack: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<(), String> {
    let parent = app.parent().ok_or_else(|| "no parent".to_owned())?;
    let staging = tempfile::Builder::new()
        .prefix(".caskade-update-")
        .tempdir_in(parent)
        .map_err(|error| error.to_string())?;
    unpack(staging.path()).map_err(|error| error.to_string())?;
    let unpacked = std::fs::read_dir(&staging)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|extension| extension == "app") && path.is_dir())
        .ok_or_else(|| caskade_core::tr!("The update has no app in it."))?;
    let old = staging.path().join("previous");
    std::fs::rename(app, &old).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&unpacked, app) {
        if std::fs::rename(&old, app).is_err() {
            let _ = staging.keep();
            return Err(caskade_core::tr!(
                "Couldn't restore the old app. It is still at {path}.",
                path = old.display()
            ));
        }
        return Err(error.to_string());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn replace_app(_bytes: &[u8]) -> Result<(), String> {
    Err(caskade_core::tr!("This copy isn't a macOS app."))
}

#[cfg(test)]
#[path = "self_update_tests.rs"]
mod tests;
