use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub use gaksi_model::{
    CHARACTER_ARCHIVE_EXT, DecodedTexture, LoadedPart, character_slug_from_path,
    is_character_archive_path,
};
use gaksi_model::{ZipCharacterArchive, is_safe_relative_path, load_package_from_path};
use gaksi_rig::{LocalizedText, ModelSpec};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Discovered character summary under `assets/characters/*/model.yaml` or `*.gaksi`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterEntry {
    pub slug: String,
    pub dir: PathBuf,
    pub name: Option<LocalizedText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intro: Option<LocalizedText>,
}

/// Loaded character package (`model.yaml` + decoded WebP layers + tray thumbnail).
#[derive(Clone, Debug)]
pub struct CharacterModel {
    pub slug: String,
    pub dir: PathBuf,
    pub spec: ModelSpec,
    pub parts: Vec<LoadedPart>,
    pub tray_icon_rgba: (u32, u32, Vec<u8>),
}

impl CharacterModel {
    /// Loads `model.yaml` and all cropped WebP parts from a character directory or `.gaksi` archive.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, CoreError> {
        let dir = dir.as_ref().to_path_buf();
        let pkg = load_package_from_path(&dir)?;
        Ok(Self {
            slug: pkg.slug,
            dir,
            spec: pkg.spec,
            parts: pkg.parts,
            tray_icon_rgba: pkg.tray_icon_rgba,
        })
    }
}

pub(crate) fn compare_character_entries(
    a: &CharacterEntry,
    b: &CharacterEntry,
) -> std::cmp::Ordering {
    a.slug
        .cmp(&b.slug)
        .then_with(|| is_character_archive_path(&a.dir).cmp(&is_character_archive_path(&b.dir)))
        .then_with(|| a.dir.cmp(&b.dir))
}

fn is_archive_file(path: &Path) -> bool {
    is_character_archive_path(path) && path.is_file()
}

/// Scans `search_roots` for character subdirectories or `.gaksi` archives containing a valid `model.yaml`.
#[must_use]
pub fn discover_characters(search_roots: &[PathBuf]) -> Vec<CharacterEntry> {
    let mut entries = Vec::new();
    let mut seen_paths = HashSet::new();

    for root in search_roots {
        let Ok(read_dir) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in read_dir.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("._"))
            {
                continue;
            }
            let path = entry.path();
            let is_dir = path.is_dir();
            let is_archive = !is_dir && is_archive_file(&path);
            if !is_dir && !is_archive {
                continue;
            }
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen_paths.insert(canonical) {
                continue;
            }
            let spec = if is_dir {
                let model_path = path.join("model.yaml");
                let Ok(raw) = std::fs::read_to_string(&model_path) else {
                    continue;
                };
                let Ok(spec) = serde_yaml_ng::from_str::<ModelSpec>(&raw) else {
                    continue;
                };
                spec
            } else {
                let Ok(mut zip) = ZipCharacterArchive::open_path(&path) else {
                    continue;
                };
                let Ok(spec) = zip.read_model_spec() else {
                    continue;
                };
                spec
            };
            let slug = character_slug_from_path(&path)
                .unwrap_or("character")
                .to_owned();
            entries.push(CharacterEntry {
                slug,
                dir: path,
                name: spec.meta.name,
                intro: spec.meta.intro,
            });
        }
    }

    entries.sort_by(compare_character_entries);
    entries
}

/// Returns the platform-appropriate user characters directory (`dev.homin.gaksi/characters`).
#[must_use]
pub fn default_user_characters_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "homin", "gaksi")
        .map(|proj| proj.data_dir().join("characters"))
}

/// Returns ordered, deduplicated character search roots (`assets/characters`, executable ancestors,
/// user data dir, and the active character's parent directory).
#[must_use]
pub fn default_character_search_roots(active_dir: Option<&Path>) -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    character_search_roots_for_exe(exe.as_deref(), active_dir)
}

/// Resolves ordered, deduplicated character search roots for a specific executable path.
#[must_use]
pub fn character_search_roots_for_exe(
    exe: Option<&Path>,
    active_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidates = vec![PathBuf::from("assets/characters")];

    if let Some(exe_path) = exe {
        let resolved_exe =
            std::fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf());
        for ancestor in resolved_exe.ancestors().skip(1).take(4) {
            for rel in ["assets/characters", "Resources/assets/characters"] {
                let candidate = ancestor.join(rel);
                if candidate.is_dir() {
                    candidates.push(candidate);
                }
            }
        }
    }

    if let Some(user_dir) = default_user_characters_dir() {
        candidates.push(user_dir);
    }
    if let Some(legacy_dir) = directories::ProjectDirs::from("dev", "homin", "ravatar")
        .map(|proj| proj.data_dir().join("characters"))
        .filter(|dir| dir.is_dir())
    {
        candidates.push(legacy_dir);
    }

    if let Some(parent) = active_dir.and_then(Path::parent)
        && !parent.as_os_str().is_empty()
    {
        candidates.push(parent.to_path_buf());
    }

    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for root in candidates {
        let key = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if seen.insert(key) {
            roots.push(root);
        }
    }
    roots
}

/// Discovers characters across `search_roots` and ensures `active` (even if outside search roots)
/// is included in the returned sorted list.
#[must_use]
pub fn discover_characters_with_active(
    search_roots: &[PathBuf],
    active: Option<&CharacterModel>,
) -> Vec<CharacterEntry> {
    let mut entries = discover_characters(search_roots);
    if let Some(model) = active {
        let active_canon = std::fs::canonicalize(&model.dir).unwrap_or_else(|_| model.dir.clone());
        let already_present = entries.iter().any(|entry| {
            std::fs::canonicalize(&entry.dir).unwrap_or_else(|_| entry.dir.clone()) == active_canon
        });
        if !already_present {
            entries.push(CharacterEntry {
                slug: model.slug.clone(),
                dir: model.dir.clone(),
                name: model.spec.meta.name.clone(),
                intro: model.spec.meta.intro.clone(),
            });
            entries.sort_by(compare_character_entries);
        }
    }
    entries
}

/// Resolves a character slug, directory path, or `.gaksi` archive path to a loadable character path.
pub fn resolve_character_dir(target: &str, search_roots: &[PathBuf]) -> Result<PathBuf, CoreError> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err(CoreError::BadRequest {
            code: "invalid_character",
            message: "character must not be empty".to_owned(),
        });
    }

    let direct = PathBuf::from(trimmed);
    if direct.join("model.yaml").is_file() || is_archive_file(&direct) {
        return Ok(direct);
    }

    let discovered = discover_characters(search_roots);
    let direct_canon = std::fs::canonicalize(&direct).ok();
    for entry in discovered {
        if entry.slug == trimmed {
            return Ok(entry.dir);
        }
        if let Some(ref target_canon) = direct_canon {
            let entry_canon =
                std::fs::canonicalize(&entry.dir).unwrap_or_else(|_| entry.dir.clone());
            if entry_canon == *target_canon {
                return Ok(entry.dir);
            }
        }
    }

    if is_safe_relative_path(trimmed) {
        for root in search_roots {
            let candidate = root.join(trimmed);
            if candidate.join("model.yaml").is_file() {
                return Ok(candidate);
            }
        }
        for root in search_roots {
            let candidate = root.join(trimmed);
            if is_archive_file(&candidate) {
                return Ok(candidate);
            }
        }
        if !is_character_archive_path(Path::new(trimmed)) {
            for ext in [CHARACTER_ARCHIVE_EXT, "zip"] {
                let archive_name = format!("{trimmed}.{ext}");
                for root in search_roots {
                    let candidate = root.join(&archive_name);
                    if is_archive_file(&candidate) {
                        return Ok(candidate);
                    }
                }
            }
        }
    }

    Err(CoreError::NotFound {
        code: "unknown_character",
        message: format!("unknown character: {trimmed}"),
    })
}
