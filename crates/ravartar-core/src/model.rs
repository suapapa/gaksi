use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use image::imageops::FilterType;
use image::{ImageReader, RgbaImage};
use ravartar_rig::{LocalizedText, ModelSpec, PartSpec};

use crate::error::CoreError;

/// Decoded RGBA8 texture with premultiplied RGB channels ready for `wgpu` upload.
#[derive(Clone, Debug)]
pub struct DecodedTexture {
    pub width: u32,
    pub height: u32,
    pub premul_rgba8: Vec<u8>,
}

/// Loaded character layer combining `model.json` metadata and premultiplied RGBA8 pixels.
#[derive(Clone, Debug)]
pub struct LoadedPart {
    pub spec: PartSpec,
    pub texture: DecodedTexture,
}

/// Discovered character summary under `assets/characters/*/model.json`.
#[derive(Clone, Debug)]
pub struct CharacterEntry {
    pub slug: String,
    pub dir: PathBuf,
    pub name: Option<LocalizedText>,
}

/// Loaded character package (`model.json` + decoded WebP layers + tray thumbnail).
#[derive(Clone, Debug)]
pub struct CharacterModel {
    pub slug: String,
    pub dir: PathBuf,
    pub spec: ModelSpec,
    pub parts: Vec<LoadedPart>,
    pub tray_icon_rgba: (u32, u32, Vec<u8>),
}

impl CharacterModel {
    /// Loads `model.json` and all cropped WebP parts from `dir`.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, CoreError> {
        let dir = dir.as_ref().to_path_buf();
        let model_path = dir.join("model.json");
        let raw = std::fs::read_to_string(&model_path).map_err(|source| CoreError::Io {
            path: model_path.clone(),
            source,
        })?;
        let spec: ModelSpec = serde_json::from_str(&raw).map_err(|source| CoreError::Json {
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

/// Scans `search_roots` for subdirectories containing a valid `model.json`.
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
            let model_path = dir.join("model.json");
            let Ok(raw) = std::fs::read_to_string(&model_path) else {
                continue;
            };
            let Ok(spec) = serde_json::from_str::<ModelSpec>(&raw) else {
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
            });
        }
    }

    entries.sort_by(|a, b| a.slug.cmp(&b.slug));
    entries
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
