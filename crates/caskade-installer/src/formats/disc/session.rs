use super::{DiscError, Result, SectorReader, parse_cue};
use crate::{
    ArtifactId, ArtifactNode, HandOff, InstallOutcome, Role, Warning,
    formats::archive::{Entry, ExtractionControl, sevenzip::SevenZip},
    input::ResolvedInput,
    probe::ProbeEngine,
    safety::{Limits, SafeDir, open_staging, sanitize_path},
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscKind {
    Pc,
    Console { platform: String },
    Unknown,
}
/// Owns the quarantined filesystem until a nested install completes. All input
/// discs remain in `files`; native insert-next-disc requests use interactive
/// fallback with the original set retained. This module never mounts a disc.
pub struct DiscSession {
    _scratch: tempfile::TempDir,
    /// Held while the session lives: a scratch folder whose lock is free
    /// belongs to a session that ended without cleaning up.
    _lock: File,
    contents: PathBuf,
    pub files: Vec<PathBuf>,
    pub entries: Vec<Entry>,
    pub artifacts: Vec<ArtifactNode>,
    pub kind: DiscKind,
    installer: Option<ArtifactId>,
    warnings: Vec<Warning>,
}
impl DiscSession {
    /// Resolve the complete set, normalize a CUE data track if necessary, list
    /// and extract via 7zz, then re-probe confined content with builtin handlers.
    /// Console classification requires filesystem evidence, never a .bin suffix.
    pub fn open(
        path: &Path,
        tool: &SevenZip,
        scratch_parent: &Path,
        limits: Limits,
        control: &mut dyn ExtractionControl,
    ) -> Result<Self> {
        control.checkpoint(0)?;
        let resolved =
            crate::input::resolve_path(path).map_err(|e| DiscError::Invalid(e.to_string()))?;
        let multi_disc = matches!(
            &resolved,
            ResolvedInput::MultiPart {
                kind: crate::input::SetKind::Discs,
                ..
            }
        );
        let (primary, members) = match resolved {
            ResolvedInput::File { path } => (path.clone(), vec![path]),
            ResolvedInput::MultiPart { primary, files, .. } => (primary, files),
            _ => return Err(DiscError::Unsupported("disc input is a folder".into())),
        };
        let parent = primary
            .parent()
            .ok_or_else(|| DiscError::Invalid("disc has no parent".into()))?;
        let files = members
            .iter()
            .map(|p| {
                let relative = p.strip_prefix(parent).map_err(|_| {
                    DiscError::Invalid("disc set escapes its input directory".into())
                })?;
                let text = relative
                    .to_str()
                    .ok_or_else(|| DiscError::Invalid("non-Unicode disc member".into()))?;
                Ok(sanitize_path(text)?)
            })
            .collect::<Result<Vec<_>>>()?;
        sweep_stale(scratch_parent);
        let scratch = tempfile::Builder::new()
            .prefix(SCRATCH_PREFIX)
            .tempdir_in(scratch_parent)?;
        let lock = File::create(scratch.path().join(SCRATCH_LOCK))?;
        lock.lock()?;
        // Use a fresh isolated .iso name. SevenZip's general input resolver may
        // otherwise promote a .bin path back to its .cue sibling.
        let image = scratch.path().join("data.iso");
        let is_cue = primary
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cue"));
        if is_cue {
            let mut bytes = vec![];
            File::open(&primary)?
                .take(1024 * 1024 + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 1024 * 1024 {
                return Err(DiscError::Limit("cue sheet"));
            }
            let text = crate::safety::decode_name(&bytes, crate::safety::NameEncoding::Detect)?;
            let track = parse_cue(&text)?;
            let candidate = parent.join(&track.file);
            let actual = dunce::canonicalize(&candidate).or_else(|error| {
                members
                    .iter()
                    .find(|p| {
                        p.to_string_lossy()
                            .eq_ignore_ascii_case(&candidate.to_string_lossy())
                    })
                    .cloned()
                    .ok_or(error)
            })?;
            if !members.contains(&actual) || !actual.starts_with(parent) {
                return Err(DiscError::Invalid(
                    "unresolved or escaping cue track".into(),
                ));
            }
            let mut view = SectorReader::new(File::open(actual)?, track)?;
            copy_image(&mut view, &image, limits.max_total_bytes, control)?;
        } else {
            let mut source = File::open(&primary)?;
            // Raw BIN images without a cue require an explicit data-track mode.
            let mut signature = [0; 8];
            source.read_exact(&mut signature)?;
            if &signature == b"MComprHD" {
                return Err(DiscError::Unsupported(
                    "CHD needs a configured CHD decoder; image was retained".into(),
                ));
            }
            source.seek(SeekFrom::Start(0))?;
            copy_image(&mut source, &image, limits.max_total_bytes, control)?;
        }
        let contents = scratch.path().join("contents");
        fs::create_dir(&contents)?;
        let tool = tool.clone().with_limits(limits);
        let entries = tool.list(&image, control)?;
        let mut writer = SafeDir::new(
            open_staging(&contents)?,
            limits,
            image.metadata()?.len(),
            true,
        );
        tool.extract(&image, scratch.path(), &mut writer, control)?;
        let extracted: Vec<_> = writer.extracted_files().map(Path::to_path_buf).collect();
        let engine = ProbeEngine::with_builtin_formats(Default::default());
        let mut artifacts = vec![];
        for path in extracted {
            control.checkpoint(0)?;
            let name = path
                .to_str()
                .ok_or_else(|| DiscError::Invalid("non-Unicode disc entry".into()))?;
            let mut node = engine
                .probe_reader(&mut writer.open_read(name)?, &path)
                .map_err(|e| DiscError::Invalid(e.to_string()))?
                .root;
            node.id = ArtifactId(format!("disc-entry:{}", artifacts.len()));
            artifacts.push(node);
        }
        let cnf = artifacts.iter().find(|n| {
            n.path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("SYSTEM.CNF"))
        });
        let console = if let Some(cnf) = cnf {
            let text = read_small(&writer, &cnf.path)?;
            let boot = text
                .lines()
                .filter_map(|line| line.split_once('='))
                .find(|(key, _)| key.trim().eq_ignore_ascii_case("BOOT"))
                .map(|(_, value)| value.trim().to_ascii_lowercase());
            boot.is_some_and(|boot| boot.starts_with("cdrom:") && boot.contains(";1"))
        } else {
            false
        };
        let autorun_path = artifacts
            .iter()
            .find(|n| {
                n.path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("autorun.inf"))
            })
            .map(|n| n.path.clone());
        let has_autorun = autorun_path.is_some();
        let autorun_target = if let Some(path) = autorun_path {
            autorun_program(&read_small(&writer, &path)?)?
        } else {
            None
        };
        promote_disc_installer(&mut artifacts, autorun_target.as_deref());
        let installers = artifacts
            .iter()
            .filter(|n| n.role == Role::Installer)
            .collect::<Vec<_>>();
        let installer = autorun_target
            .and_then(|target| {
                installers
                    .iter()
                    .find(|n| {
                        n.path
                            .to_string_lossy()
                            .eq_ignore_ascii_case(&target.to_string_lossy())
                    })
                    .copied()
            })
            .or_else(|| {
                if installers.len() == 1 {
                    Some(installers[0])
                } else {
                    None
                }
            })
            .map(|n| n.id.clone());
        let kind = if console {
            let probe = crate::formats::rom::RomProbe::default();
            let platform = probe
                .platforms()
                .iter()
                .find(|p| p.id == "sony_playstation")
                .ok_or_else(|| {
                    DiscError::Unsupported("PlayStation Platform definition is unavailable".into())
                })?;
            DiscKind::Console {
                platform: platform.id.clone(),
            }
        } else if has_autorun || !installers.is_empty() {
            DiscKind::Pc
        } else {
            DiscKind::Unknown
        };
        let warnings = if multi_disc {
            vec![Warning {
                code: "disc_interactive_fallback".into(),
                message: "All discs are retained together. Insert-next-disc requests use the interactive installer fallback; automatic mounting is not enabled.".into(),
                path: None,
            }]
        } else {
            vec![]
        };
        Ok(Self {
            _scratch: scratch,
            _lock: lock,
            contents,
            files,
            entries,
            artifacts,
            kind,
            installer,
            warnings,
        })
    }
    pub fn handoff(&self) -> Option<InstallOutcome> {
        let DiscKind::Console { platform } = &self.kind else {
            return None;
        };
        Some(InstallOutcome::HandOff(HandOff::Rom {
            platform: platform.clone(),
            files: self.files.clone(),
        }))
    }
    /// Installer bytes are owned by this session. Keep it alive throughout
    /// planning/execution, and use these sources with the normal family handler.
    pub fn installer(&self) -> Result<&ArtifactNode> {
        if self.kind != DiscKind::Pc {
            return Err(DiscError::Unsupported("disc is not a PC installer".into()));
        }
        self.installer
            .as_ref()
            .and_then(|id| self.artifacts.iter().find(|n| &n.id == id))
            .ok_or_else(|| {
                DiscError::Unsupported(
                    "PC disc has no unique validated installer; select one explicitly".into(),
                )
            })
    }
    pub fn question(&self) -> Option<crate::Question> {
        if self.kind != DiscKind::Pc || self.installer.is_some() {
            return None;
        }
        let artifacts = self
            .artifacts
            .iter()
            .filter(|node| node.role == Role::Installer)
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        (artifacts.len() > 1).then_some(crate::Question::ChooseInstaller { artifacts })
    }
    pub fn installer_path(&self) -> Result<PathBuf> {
        Ok(self.contents.join(&self.installer()?.path))
    }
    pub fn sources(&self) -> BTreeMap<ArtifactId, PathBuf> {
        self.artifacts
            .iter()
            .map(|n| (n.id.clone(), self.contents.join(&n.path)))
            .collect()
    }
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }
    pub fn contents(&self) -> &Path {
        &self.contents
    }
}
const SCRATCH_PREFIX: &str = "caskade-disc-";
const SCRATCH_LOCK: &str = ".lock";
/// A scratch folder with no lock is either one being made right now or one
/// left from before sessions locked theirs.
const UNLOCKED_GRACE: std::time::Duration = std::time::Duration::from_secs(600);

/// Removes the scratch folders (a full copy of a disc image and its
/// contents, gigabytes each) of sessions that ended without dropping theirs:
/// the app quit or was killed mid-install. Folders of live sessions, in this
/// process or another, stay: their lock is held.
fn sweep_stale(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(SCRATCH_PREFIX)
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let dir = entry.path();
        let stale = match File::open(dir.join(SCRATCH_LOCK)) {
            Ok(lock) => lock.try_lock().is_ok(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > UNLOCKED_GRACE)),
            Err(_) => false,
        };
        if stale {
            match fs::remove_dir_all(&dir) {
                Ok(()) => {
                    tracing::info!(dir = %dir.display(), "removed a stale disc scratch folder")
                }
                Err(error) => {
                    tracing::warn!(%error, dir = %dir.display(), "stale disc scratch folder not removed")
                }
            }
        }
    }
}

fn copy_image(
    source: &mut (impl Read + Seek),
    destination: &Path,
    limit: u64,
    control: &mut dyn ExtractionControl,
) -> Result<()> {
    let size = source.seek(SeekFrom::End(0))?;
    if size > limit {
        return Err(DiscError::Limit("disc image"));
    }
    source.seek(SeekFrom::Start(0))?;
    control.checkpoint(size.saturating_mul(2))?;
    let mut output = File::create(destination)?;
    let mut bytes = [0; 65536];
    let mut copied = 0u64;
    loop {
        control.checkpoint(0)?;
        let n = source.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        copied = copied
            .checked_add(n as u64)
            .filter(|total| *total <= limit)
            .ok_or(DiscError::Limit("disc image"))?;
        output.write_all(&bytes[..n])?;
    }
    output.flush()?;
    Ok(())
}
fn read_small(dir: &SafeDir, path: &Path) -> Result<String> {
    let mut bytes = vec![];
    dir.open_read(
        path.to_str()
            .ok_or_else(|| DiscError::Invalid("non-Unicode disc path".into()))?,
    )?
    .take(65537)
    .read_to_end(&mut bytes)?;
    if bytes.len() > 65536 {
        return Err(DiscError::Limit("disc metadata"));
    }
    Ok(crate::safety::decode_name(
        &bytes,
        crate::safety::NameEncoding::Detect,
    )?)
}
fn autorun_program(text: &str) -> Result<Option<PathBuf>> {
    let mut section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.eq_ignore_ascii_case("[autorun]");
            continue;
        }
        if !section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("open") {
            continue;
        }
        let value = value.trim();
        let program = if let Some(tail) = value.strip_prefix('"') {
            tail.split_once('"')
                .ok_or_else(|| DiscError::Invalid("unterminated autorun program".into()))?
                .0
        } else {
            value.split_whitespace().next().unwrap_or("")
        };
        return Ok(Some(sanitize_path(program)?));
    }
    Ok(None)
}

/// Promotes a custom Windows PE setup executable on a PC disc to
/// [`Role::Installer`] when `autorun.inf` names it, or when no known installer
/// format was detected and there is a single top-level `setup*.exe` or
/// `install*.exe`. Non-PE files, DLLs, uninstallers and redistributables are
/// never promoted.
fn promote_disc_installer(artifacts: &mut [ArtifactNode], autorun_target: Option<&Path>) {
    let is_custom_pe_exe = |node: &ArtifactNode| {
        node.format == crate::Format::Pe
            && node.role == Role::Application
            && node
                .path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    };
    if let Some(target) = autorun_target
        && let Some(node) = artifacts.iter_mut().find(|n| {
            n.path
                .to_string_lossy()
                .eq_ignore_ascii_case(&target.to_string_lossy())
        })
        && is_custom_pe_exe(node)
    {
        node.role = Role::Installer;
        return;
    }
    if artifacts.iter().any(|n| n.role == Role::Installer) {
        return;
    }
    let named: Vec<usize> = artifacts
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            is_custom_pe_exe(n)
                && n.path.parent().is_none_or(|p| p.as_os_str().is_empty())
                && n.path.file_name().is_some_and(|name| {
                    let lower = name.to_string_lossy().to_ascii_lowercase();
                    lower.starts_with("setup") || lower.starts_with("install")
                })
        })
        .map(|(i, _)| i)
        .collect();
    if named.len() == 1 {
        artifacts[named[0]].role = Role::Installer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Format, PayloadPlatform};
    use std::collections::BTreeMap;

    fn node(id: &str, path: &str, format: Format, role: Role) -> ArtifactNode {
        ArtifactNode {
            id: ArtifactId(id.into()),
            path: path.into(),
            format,
            platform: PayloadPlatform::Windows,
            role,
            size: Some(1024),
            facts: BTreeMap::new(),
            children: vec![],
            children_complete: true,
        }
    }

    #[test]
    fn autorun_promotes_custom_pe_setup_but_not_dll_or_uninstaller() {
        let mut artifacts = vec![
            node("0", "setup.exe", Format::Pe, Role::Application),
            node("1", "hoodlum.bin", Format::Unknown, Role::Data),
        ];
        promote_disc_installer(&mut artifacts, Some(Path::new("setup.exe")));
        assert_eq!(artifacts[0].role, Role::Installer);

        let mut dll_and_unins = vec![
            node("0", "helper.dll", Format::Pe, Role::Application),
            node("1", "unins000.exe", Format::Pe, Role::Uninstaller),
        ];
        promote_disc_installer(&mut dll_and_unins, Some(Path::new("helper.dll")));
        assert_eq!(dll_and_unins[0].role, Role::Application);
        promote_disc_installer(&mut dll_and_unins, Some(Path::new("unins000.exe")));
        assert_eq!(dll_and_unins[1].role, Role::Uninstaller);
    }

    #[test]
    fn sweep_removes_only_unlocked_scratch_folders() {
        let parent = tempfile::tempdir().unwrap();
        let live = parent.path().join("caskade-disc-live");
        let ended = parent.path().join("caskade-disc-ended");
        let fresh = parent.path().join("caskade-disc-fresh");
        let other = parent.path().join("someone-else");
        for dir in [&live, &ended, &fresh, &other] {
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("data.iso"), b"iso").unwrap();
        }
        let held = File::create(live.join(SCRATCH_LOCK)).unwrap();
        held.lock().unwrap();
        File::create(ended.join(SCRATCH_LOCK)).unwrap();
        sweep_stale(parent.path());
        assert!(
            live.join("data.iso").exists(),
            "a live session's folder stays"
        );
        assert!(!ended.exists(), "an ended session's folder goes");
        assert!(
            fresh.exists(),
            "an unlocked folder younger than the grace stays"
        );
        assert!(other.exists(), "folders that aren't disc scratch stay");
        drop(held);
        sweep_stale(parent.path());
        assert!(!live.exists());
    }

    #[test]
    fn unique_top_level_setup_exe_promotes_without_autorun() {
        let mut artifacts = vec![
            node("0", "Setup.exe", Format::Pe, Role::Application),
            node("1", "data/game.exe", Format::Pe, Role::Application),
        ];
        promote_disc_installer(&mut artifacts, None);
        assert_eq!(artifacts[0].role, Role::Installer);
        assert_eq!(artifacts[1].role, Role::Application);
    }
}
