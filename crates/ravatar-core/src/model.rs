use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use image::imageops::FilterType;
use image::{ImageReader, RgbaImage};
use ravatar_rig::{LocalizedText, ModelSpec, PartSpec};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Decoded RGBA8 texture with premultiplied RGB channels ready for `wgpu` upload.
#[derive(Clone, Debug)]
pub struct DecodedTexture {
    pub width: u32,
    pub height: u32,
    pub premul_rgba8: Vec<u8>,
}

/// Loaded character layer combining `model.yaml` metadata and premultiplied RGBA8 pixels.
#[derive(Clone, Debug)]
pub struct LoadedPart {
    pub spec: PartSpec,
    pub texture: DecodedTexture,
}

/// Discovered character summary under `assets/characters/*/model.yaml`.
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
    /// Loads `model.yaml` and all cropped WebP parts from `dir`.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, CoreError> {
        let dir = dir.as_ref().to_path_buf();
        let model_path = dir.join("model.yaml");
        let raw = std::fs::read_to_string(&model_path).map_err(|source| CoreError::Io {
            path: model_path.clone(),
            source,
        })?;
        let spec: ModelSpec = serde_yaml::from_str(&raw).map_err(|source| CoreError::Yaml {
            path: model_path.clone(),
            source,
        })?;

        let mut seen_ids = HashSet::with_capacity(spec.parts.len());
        let mut sorted_specs = spec.parts.clone();
        sorted_specs.sort_by(|a, b| a.z.total_cmp(&b.z));

        let mut parts = Vec::with_capacity(sorted_specs.len());
        let mut head_base_rgba: Option<RgbaImage> = None;

        for part_spec in sorted_specs {
            if !seen_ids.insert(part_spec.id.clone()) {
                return Err(CoreError::DuplicatePartId { id: part_spec.id });
            }
            if !is_safe_relative_path(&part_spec.src) {
                return Err(CoreError::UnsafePartPath {
                    id: part_spec.id,
                    src: part_spec.src,
                });
            }

            let part_path = dir.join(&part_spec.src);
            let rgba = decode_rgba8(&part_path)?;
            if part_spec.id == "head_base" && head_base_rgba.is_none() {
                head_base_rgba = Some(rgba.clone());
            }

            let width = rgba.width();
            let height = rgba.height();
            let premul_rgba8 = premultiply_rgba8(rgba.into_raw());

            parts.push(LoadedPart {
                spec: part_spec,
                texture: DecodedTexture {
                    width,
                    height,
                    premul_rgba8,
                },
            });
        }

        let tray_icon_rgba = build_tray_icon(&dir, &spec, head_base_rgba.as_ref());
        let slug = dir
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("character")
            .to_owned();

        Ok(Self {
            slug,
            dir,
            spec,
            parts,
            tray_icon_rgba,
        })
    }
}

/// Scans `search_roots` for subdirectories containing a valid `model.yaml`.
#[must_use]
pub fn discover_characters(search_roots: &[PathBuf]) -> Vec<CharacterEntry> {
    let mut entries = Vec::new();
    let mut seen_dirs = HashSet::new();

    for root in search_roots {
        let Ok(read_dir) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let canonical = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            if !seen_dirs.insert(canonical) {
                continue;
            }
            let model_path = dir.join("model.yaml");
            let Ok(raw) = std::fs::read_to_string(&model_path) else {
                continue;
            };
            let Ok(spec) = serde_yaml::from_str::<ModelSpec>(&raw) else {
                continue;
            };
            let slug = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("character")
                .to_owned();
            entries.push(CharacterEntry {
                slug,
                dir,
                name: spec.meta.name,
                intro: spec.meta.intro,
            });
        }
    }

    entries.sort_by(|a, b| a.slug.cmp(&b.slug));
    entries
}

/// Returns the platform-appropriate user characters directory (`io.ravatar.ravatar/characters`).
#[must_use]
pub fn default_user_characters_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("io", "ravatar", "ravatar")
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
            entries.sort_by(|a, b| a.slug.cmp(&b.slug));
        }
    }
    entries
}

/// Resolves a character slug or directory path to a directory containing `model.yaml`.
pub fn resolve_character_dir(target: &str, search_roots: &[PathBuf]) -> Result<PathBuf, CoreError> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err(CoreError::BadRequest {
            code: "invalid_character",
            message: "character must not be empty".to_owned(),
        });
    }

    let direct = PathBuf::from(trimmed);
    if direct.join("model.yaml").is_file() {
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
    }

    Err(CoreError::NotFound {
        code: "unknown_character",
        message: format!("unknown character: {trimmed}"),
    })
}

fn is_safe_relative_path(src: &str) -> bool {
    if src.is_empty() || src.contains('\\') {
        return false;
    }
    let path = Path::new(src);
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn decode_rgba8(path: &Path) -> Result<RgbaImage, CoreError> {
    let reader = ImageReader::open(path)
        .map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?
        .with_guessed_format()
        .map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    let dyn_img = reader.decode().map_err(|source| CoreError::Image {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(dyn_img.into_rgba8())
}

fn premultiply_rgba8(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
        px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
        px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
    }
    rgba
}

fn build_tray_icon(
    dir: &Path,
    spec: &ModelSpec,
    head_base: Option<&RgbaImage>,
) -> (u32, u32, Vec<u8>) {
    const ICON_SIZE: u32 = 44;

    let master_path = dir.join("master.png");
    if let Ok(master) = decode_rgba8(&master_path) {
        let head = spec.landmarks.head;
        let side = head.w.max(head.h) * 1.15;
        let cx = head.x + head.w * 0.5;
        let cy = head.y + head.h * 0.48;
        let x0 = (cx - side * 0.5).max(0.0).floor() as u32;
        let y0 = (cy - side * 0.5).max(0.0).floor() as u32;
        let crop_w = (side.round() as u32).min(master.width().saturating_sub(x0));
        let crop_h = (side.round() as u32).min(master.height().saturating_sub(y0));
        if crop_w > 0 && crop_h > 0 {
            let cropped = image::imageops::crop_imm(&master, x0, y0, crop_w, crop_h).to_image();
            let resized =
                image::imageops::resize(&cropped, ICON_SIZE, ICON_SIZE, FilterType::Lanczos3);
            return (ICON_SIZE, ICON_SIZE, resized.into_raw());
        }
    }

    if let Some(head_img) = head_base {
        let side = head_img.width().min(head_img.height()).max(1);
        let x0 = (head_img.width() - side) / 2;
        let y0 = 0;
        let cropped = image::imageops::crop_imm(head_img, x0, y0, side, side).to_image();
        let resized = image::imageops::resize(&cropped, ICON_SIZE, ICON_SIZE, FilterType::Lanczos3);
        return (ICON_SIZE, ICON_SIZE, resized.into_raw());
    }

    let mut fallback = vec![0u8; (ICON_SIZE * ICON_SIZE * 4) as usize];
    for px in fallback.as_chunks_mut::<4>().0 {
        *px = [255, 125, 157, 255];
    }
    (ICON_SIZE, ICON_SIZE, fallback)
}
