use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor, Read};
use std::path::{Component, Path, PathBuf};

use image::imageops::FilterType;
use image::{ImageReader, RgbaImage};
use ravatar_rig::{LocalizedText, ModelSpec, PartSpec};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

const MAX_ZIP_ENTRIES: usize = 4096;
const MAX_ZIP_YAML_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ZIP_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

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

/// Discovered character summary under `assets/characters/*/model.yaml` or `*.zip`.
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
    /// Loads `model.yaml` and all cropped WebP parts from a character directory or `.zip` archive.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, CoreError> {
        let dir = dir.as_ref().to_path_buf();
        let mut source = CharacterSource::open(&dir)?;
        let spec = source.read_model_spec()?;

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

            let rgba = source.decode_image(&part_spec.src)?;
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

        let master_rgba = source.try_decode_optional_image("master.png");
        let tray_icon_rgba = build_tray_icon(master_rgba.as_ref(), &spec, head_base_rgba.as_ref());
        let slug = character_slug_from_path(&dir)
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

/// Returns `true` if `path` uses a `.zip` extension (case-insensitive).
#[must_use]
pub fn is_zip_character_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

/// Derives the character slug from a character directory or `.zip` archive path.
#[must_use]
pub fn character_slug_from_path(path: &Path) -> Option<&str> {
    let name = if is_zip_character_path(path) {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.and_then(|s| s.to_str()).filter(|s| !s.is_empty())
}

pub(crate) fn compare_character_entries(
    a: &CharacterEntry,
    b: &CharacterEntry,
) -> std::cmp::Ordering {
    a.slug
        .cmp(&b.slug)
        .then_with(|| is_zip_character_path(&a.dir).cmp(&is_zip_character_path(&b.dir)))
        .then_with(|| a.dir.cmp(&b.dir))
}

fn is_zip_file(path: &Path) -> bool {
    is_zip_character_path(path) && path.is_file()
}

/// Scans `search_roots` for character subdirectories or `.zip` archives containing a valid `model.yaml`.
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
            let is_zip = !is_dir && is_zip_file(&path);
            if !is_dir && !is_zip {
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
                let Ok(mut zip) = ZipCharacterArchive::open(&path) else {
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

/// Returns the platform-appropriate user characters directory (`dev.homin.ravatar/characters`).
#[must_use]
pub fn default_user_characters_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "homin", "ravatar")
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
            entries.sort_by(compare_character_entries);
        }
    }
    entries
}

/// Resolves a character slug, directory path, or `.zip` archive path to a loadable character path.
pub fn resolve_character_dir(target: &str, search_roots: &[PathBuf]) -> Result<PathBuf, CoreError> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err(CoreError::BadRequest {
            code: "invalid_character",
            message: "character must not be empty".to_owned(),
        });
    }

    let direct = PathBuf::from(trimmed);
    if direct.join("model.yaml").is_file() || is_zip_file(&direct) {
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
            if is_zip_file(&candidate) {
                return Ok(candidate);
            }
        }
        if !is_zip_character_path(Path::new(trimmed)) {
            let zip_name = format!("{trimmed}.zip");
            for root in search_roots {
                let candidate = root.join(&zip_name);
                if is_zip_file(&candidate) {
                    return Ok(candidate);
                }
            }
        }
    }

    Err(CoreError::NotFound {
        code: "unknown_character",
        message: format!("unknown character: {trimmed}"),
    })
}

enum CharacterSource {
    Directory(PathBuf),
    Zip(ZipCharacterArchive),
}

impl CharacterSource {
    fn open(path: &Path) -> Result<Self, CoreError> {
        if path.is_dir() {
            Ok(Self::Directory(path.to_path_buf()))
        } else if is_zip_character_path(path) {
            Ok(Self::Zip(ZipCharacterArchive::open(path)?))
        } else {
            Ok(Self::Directory(path.to_path_buf()))
        }
    }

    fn read_model_spec(&mut self) -> Result<ModelSpec, CoreError> {
        match self {
            Self::Directory(dir) => {
                let model_path = dir.join("model.yaml");
                let raw = std::fs::read_to_string(&model_path).map_err(|source| CoreError::Io {
                    path: model_path.clone(),
                    source,
                })?;
                serde_yaml_ng::from_str(&raw).map_err(|source| CoreError::Yaml {
                    path: model_path,
                    source,
                })
            }
            Self::Zip(zip) => zip.read_model_spec(),
        }
    }

    fn decode_image(&mut self, rel_path: &str) -> Result<RgbaImage, CoreError> {
        match self {
            Self::Directory(dir) => decode_rgba8(&dir.join(rel_path)),
            Self::Zip(zip) => zip.decode_image(rel_path),
        }
    }

    fn try_decode_optional_image(&mut self, rel_path: &str) -> Option<RgbaImage> {
        match self {
            Self::Directory(dir) => decode_rgba8(&dir.join(rel_path)).ok(),
            Self::Zip(zip) => zip.try_decode_optional_image(rel_path),
        }
    }
}

struct ZipCharacterArchive {
    path: PathBuf,
    archive: zip::ZipArchive<BufReader<std::fs::File>>,
    entries: HashMap<String, usize>,
}

impl ZipCharacterArchive {
    fn open(path: &Path) -> Result<Self, CoreError> {
        let file = std::fs::File::open(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let archive = zip::ZipArchive::new(BufReader::new(file)).map_err(|err| CoreError::Zip {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;

        if archive.len() > MAX_ZIP_ENTRIES {
            return Err(CoreError::Zip {
                path: path.to_path_buf(),
                message: format!("archive exceeds maximum of {MAX_ZIP_ENTRIES} entries"),
            });
        }

        let mut all_files = HashMap::new();
        let mut model_yaml_candidates = Vec::new();
        for idx in 0..archive.len() {
            let Some(Ok(raw_name)) = archive.name_for_index(idx) else {
                continue;
            };
            let Some(segments) = normalize_zip_entry_path(raw_name.as_ref()) else {
                continue;
            };
            let norm_key = segments.join("/");
            if let Entry::Vacant(vacant) = all_files.entry(norm_key) {
                vacant.insert(idx);
                if segments.last().map(String::as_str) == Some("model.yaml") {
                    model_yaml_candidates.push(segments);
                }
            }
        }

        let prefix = match model_yaml_candidates.len() {
            0 => {
                return Err(CoreError::Zip {
                    path: path.to_path_buf(),
                    message: "archive does not contain model.yaml".to_owned(),
                });
            }
            1 => {
                let candidate = &model_yaml_candidates[0];
                match candidate.len() {
                    1 => String::new(),
                    2 => format!("{}/", candidate[0]),
                    _ => {
                        return Err(CoreError::Zip {
                            path: path.to_path_buf(),
                            message: "model.yaml must be at archive root or inside a single top-level folder".to_owned(),
                        });
                    }
                }
            }
            _ => {
                return Err(CoreError::Zip {
                    path: path.to_path_buf(),
                    message: "archive contains multiple model.yaml files".to_owned(),
                });
            }
        };

        let entries = if prefix.is_empty() {
            all_files
        } else {
            all_files
                .into_iter()
                .filter_map(|(k, idx)| k.strip_prefix(&prefix).map(|rel| (rel.to_owned(), idx)))
                .collect()
        };

        Ok(Self {
            path: path.to_path_buf(),
            archive,
            entries,
        })
    }

    fn read_bytes(&mut self, rel_path: &str, max_bytes: u64) -> Result<Vec<u8>, CoreError> {
        let key = normalize_safe_relative_path(rel_path).ok_or_else(|| CoreError::Zip {
            path: self.path.clone(),
            message: format!("invalid relative path `{rel_path}` in archive"),
        })?;
        let Some(&idx) = self.entries.get(&key) else {
            return Err(CoreError::Zip {
                path: self.path.clone(),
                message: format!("missing entry `{rel_path}` in archive"),
            });
        };
        let entry = self.archive.by_index(idx).map_err(|err| CoreError::Zip {
            path: self.path.clone(),
            message: format!("failed to open `{rel_path}` in archive: {err}"),
        })?;
        if entry.is_dir() || entry.is_symlink() {
            return Err(CoreError::Zip {
                path: self.path.clone(),
                message: format!("entry `{rel_path}` is not a regular file"),
            });
        }
        if entry.size() > max_bytes {
            return Err(CoreError::Zip {
                path: self.path.clone(),
                message: format!(
                    "entry `{rel_path}` exceeds maximum allowed size ({max_bytes} bytes)"
                ),
            });
        }
        let cap = usize::try_from(entry.size().min(max_bytes)).unwrap_or(0);
        let mut buf = Vec::with_capacity(cap);
        entry
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| CoreError::Zip {
                path: self.path.clone(),
                message: format!("failed to read `{rel_path}` in archive: {err}"),
            })?;
        if (buf.len() as u64) > max_bytes {
            return Err(CoreError::Zip {
                path: self.path.clone(),
                message: format!(
                    "entry `{rel_path}` exceeds maximum allowed size ({max_bytes} bytes)"
                ),
            });
        }
        Ok(buf)
    }

    fn read_model_spec(&mut self) -> Result<ModelSpec, CoreError> {
        let bytes = self.read_bytes("model.yaml", MAX_ZIP_YAML_BYTES)?;
        let raw = String::from_utf8(bytes).map_err(|err| CoreError::Zip {
            path: self.path.clone(),
            message: format!("model.yaml is not valid UTF-8: {err}"),
        })?;
        serde_yaml_ng::from_str(&raw).map_err(|source| CoreError::Yaml {
            path: self.path.join("model.yaml"),
            source,
        })
    }

    fn decode_image(&mut self, rel_path: &str) -> Result<RgbaImage, CoreError> {
        let bytes = self.read_bytes(rel_path, MAX_ZIP_IMAGE_BYTES)?;
        decode_rgba8_bytes(&bytes, &self.path.join(rel_path))
    }

    fn try_decode_optional_image(&mut self, rel_path: &str) -> Option<RgbaImage> {
        let key = normalize_safe_relative_path(rel_path)?;
        if !self.entries.contains_key(&key) {
            return None;
        }
        self.decode_image(rel_path).ok()
    }
}

fn normalize_zip_entry_path(raw: &str) -> Option<Vec<String>> {
    if raw.is_empty()
        || raw.contains('\0')
        || raw.starts_with(['/', '\\'])
        || raw.ends_with(['/', '\\'])
    {
        return None;
    }
    let mut segments = Vec::new();
    for seg in raw.split(['/', '\\']) {
        if seg == ".." {
            return None;
        }
        if seg.is_empty() || seg == "." {
            continue;
        }
        segments.push(seg.to_owned());
    }
    if segments.is_empty() || segments[0].contains(':') {
        return None;
    }
    if segments.iter().any(|s| s == "__MACOSX") {
        return None;
    }
    if let Some(last) = segments.last()
        && (last.starts_with("._") || last == ".DS_Store" || last.eq_ignore_ascii_case("Thumbs.db"))
    {
        return None;
    }
    Some(segments)
}

fn normalize_safe_relative_path(src: &str) -> Option<String> {
    if !is_safe_relative_path(src) {
        return None;
    }
    let mut segments = Vec::new();
    for comp in Path::new(src).components() {
        if let Component::Normal(part) = comp {
            segments.push(part.to_str()?);
        }
    }
    if segments.is_empty() {
        return None;
    }
    Some(segments.join("/"))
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

fn decode_rgba8_bytes(bytes: &[u8], path: &Path) -> Result<RgbaImage, CoreError> {
    let reader = ImageReader::new(Cursor::new(bytes))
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
    master: Option<&RgbaImage>,
    spec: &ModelSpec,
    head_base: Option<&RgbaImage>,
) -> (u32, u32, Vec<u8>) {
    const ICON_SIZE: u32 = 44;

    if let Some(master) = master {
        let head = spec.landmarks.head;
        let side = head.w.max(head.h) * 1.15;
        let cx = head.x + head.w * 0.5;
        let cy = head.y + head.h * 0.48;
        let x0 = (cx - side * 0.5).max(0.0).floor() as u32;
        let y0 = (cy - side * 0.5).max(0.0).floor() as u32;
        let crop_w = (side.round() as u32).min(master.width().saturating_sub(x0));
        let crop_h = (side.round() as u32).min(master.height().saturating_sub(y0));
        if crop_w > 0 && crop_h > 0 {
            let cropped = image::imageops::crop_imm(master, x0, y0, crop_w, crop_h).to_image();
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
