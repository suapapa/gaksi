//! Shared character package parsing, in-memory/file `.gaksi` zip extraction, and WebP/PNG premultiplied decoding.

#![forbid(unsafe_code)]

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Component, Path, PathBuf};

use gaksi_rig::{ModelSpec, PartSpec};
use image::imageops::FilterType;
use image::{ImageReader, RgbaImage};
use thiserror::Error;

pub const MAX_ZIP_ENTRIES: usize = 4096;
pub const MAX_ZIP_YAML_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_ZIP_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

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

/// Decoded character package (`model.yaml` + cropped WebP layers + tray thumbnail).
#[derive(Clone, Debug)]
pub struct LoadedPackage {
    pub slug: String,
    pub spec: ModelSpec,
    pub parts: Vec<LoadedPart>,
    pub tray_icon_rgba: (u32, u32, Vec<u8>),
}

/// Errors produced while validating or decoding a character directory or `.gaksi` archive.
#[derive(Debug, Error)]
pub enum ModelError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("YAML parse error at {path}: {source}")]
    Yaml {
        path: PathBuf,
        #[source]
        source: serde_yaml_ng::Error,
    },

    #[error("image decode error at {path}: {source}")]
    Image {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },

    #[error("zip archive error at {path}: {message}")]
    Zip { path: PathBuf, message: String },

    #[error("unsafe relative path for part `{id}`: {src}")]
    UnsafePartPath { id: String, src: String },

    #[error("duplicate part id `{id}` in model.yaml")]
    DuplicatePartId { id: String },
}

/// Generic reader over a validated `.gaksi` character package (`BufReader<File>` or `Cursor<&[u8]>`).
pub struct ZipCharacterArchive<R: Read + Seek> {
    path: PathBuf,
    archive: zip::ZipArchive<R>,
    entries: HashMap<String, usize>,
}

impl ZipCharacterArchive<BufReader<std::fs::File>> {
    /// Opens and indexes a `.gaksi` character package from disk.
    pub fn open_path(path: &Path) -> Result<Self, ModelError> {
        let file = std::fs::File::open(path).map_err(|source| ModelError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::open_reader(BufReader::new(file), path)
    }
}

impl<R: Read + Seek> ZipCharacterArchive<R> {
    /// Opens and indexes a `.gaksi` character package from any seekable byte stream.
    pub fn open_reader(reader: R, label: impl Into<PathBuf>) -> Result<Self, ModelError> {
        let path = label.into();
        let archive = zip::ZipArchive::new(reader).map_err(|err| ModelError::Zip {
            path: path.clone(),
            message: err.to_string(),
        })?;

        if archive.len() > MAX_ZIP_ENTRIES {
            return Err(ModelError::Zip {
                path,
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
                return Err(ModelError::Zip {
                    path,
                    message: "archive does not contain model.yaml".to_owned(),
                });
            }
            1 => {
                let candidate = &model_yaml_candidates[0];
                match candidate.len() {
                    1 => String::new(),
                    2 => format!("{}/", candidate[0]),
                    _ => {
                        return Err(ModelError::Zip {
                            path,
                            message: "model.yaml must be at archive root or inside a single top-level folder".to_owned(),
                        });
                    }
                }
            }
            _ => {
                return Err(ModelError::Zip {
                    path,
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
            path,
            archive,
            entries,
        })
    }

    fn read_bytes(&mut self, rel_path: &str, max_bytes: u64) -> Result<Vec<u8>, ModelError> {
        let key = normalize_safe_relative_path(rel_path).ok_or_else(|| ModelError::Zip {
            path: self.path.clone(),
            message: format!("invalid relative path `{rel_path}` in archive"),
        })?;
        let Some(&idx) = self.entries.get(&key) else {
            return Err(ModelError::Zip {
                path: self.path.clone(),
                message: format!("missing entry `{rel_path}` in archive"),
            });
        };
        let entry = self.archive.by_index(idx).map_err(|err| ModelError::Zip {
            path: self.path.clone(),
            message: format!("failed to open `{rel_path}` in archive: {err}"),
        })?;
        if entry.is_dir() || entry.is_symlink() {
            return Err(ModelError::Zip {
                path: self.path.clone(),
                message: format!("entry `{rel_path}` is not a regular file"),
            });
        }
        if entry.size() > max_bytes {
            return Err(ModelError::Zip {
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
            .map_err(|err| ModelError::Zip {
                path: self.path.clone(),
                message: format!("failed to read `{rel_path}` in archive: {err}"),
            })?;
        if (buf.len() as u64) > max_bytes {
            return Err(ModelError::Zip {
                path: self.path.clone(),
                message: format!(
                    "entry `{rel_path}` exceeds maximum allowed size ({max_bytes} bytes)"
                ),
            });
        }
        Ok(buf)
    }

    /// Reads and parses `model.yaml` from the archive.
    pub fn read_model_spec(&mut self) -> Result<ModelSpec, ModelError> {
        let bytes = self.read_bytes("model.yaml", MAX_ZIP_YAML_BYTES)?;
        let raw = String::from_utf8(bytes).map_err(|err| ModelError::Zip {
            path: self.path.clone(),
            message: format!("model.yaml is not valid UTF-8: {err}"),
        })?;
        serde_yaml_ng::from_str(&raw).map_err(|source| ModelError::Yaml {
            path: self.path.join("model.yaml"),
            source,
        })
    }

    /// Decodes a part image from the archive into straight RGBA8.
    pub fn decode_image(&mut self, rel_path: &str) -> Result<RgbaImage, ModelError> {
        let bytes = self.read_bytes(rel_path, MAX_ZIP_IMAGE_BYTES)?;
        decode_rgba8_bytes(&bytes, &self.path.join(rel_path))
    }

    /// Best-effort decode for optional images such as `master.png`.
    pub fn try_decode_optional_image(&mut self, rel_path: &str) -> Option<RgbaImage> {
        let key = normalize_safe_relative_path(rel_path)?;
        if !self.entries.contains_key(&key) {
            return None;
        }
        self.decode_image(rel_path).ok()
    }
}

trait PackageSource {
    fn read_model_spec(&mut self) -> Result<ModelSpec, ModelError>;
    fn decode_image(&mut self, rel_path: &str) -> Result<RgbaImage, ModelError>;
    fn try_decode_optional_image(&mut self, rel_path: &str) -> Option<RgbaImage>;
}

struct DirSource(PathBuf);

impl PackageSource for DirSource {
    fn read_model_spec(&mut self) -> Result<ModelSpec, ModelError> {
        let model_path = self.0.join("model.yaml");
        let raw = std::fs::read_to_string(&model_path).map_err(|source| ModelError::Io {
            path: model_path.clone(),
            source,
        })?;
        serde_yaml_ng::from_str(&raw).map_err(|source| ModelError::Yaml {
            path: model_path,
            source,
        })
    }

    fn decode_image(&mut self, rel_path: &str) -> Result<RgbaImage, ModelError> {
        decode_rgba8_file(&self.0.join(rel_path))
    }

    fn try_decode_optional_image(&mut self, rel_path: &str) -> Option<RgbaImage> {
        decode_rgba8_file(&self.0.join(rel_path)).ok()
    }
}

impl<R: Read + Seek> PackageSource for ZipCharacterArchive<R> {
    fn read_model_spec(&mut self) -> Result<ModelSpec, ModelError> {
        Self::read_model_spec(self)
    }

    fn decode_image(&mut self, rel_path: &str) -> Result<RgbaImage, ModelError> {
        Self::decode_image(self, rel_path)
    }

    fn try_decode_optional_image(&mut self, rel_path: &str) -> Option<RgbaImage> {
        Self::try_decode_optional_image(self, rel_path)
    }
}

/// Loads `model.yaml` and all cropped WebP layers from an in-memory `.gaksi` zip byte slice (suitable for WASM).
pub fn load_package_from_zip_bytes(
    slug: impl Into<String>,
    bytes: &[u8],
) -> Result<LoadedPackage, ModelError> {
    let slug = slug.into();
    let label = if slug.is_empty() {
        PathBuf::from("archive.gaksi")
    } else {
        PathBuf::from(format!("{slug}.gaksi"))
    };
    let mut source = ZipCharacterArchive::open_reader(Cursor::new(bytes), label)?;
    let display_slug = if slug.is_empty() {
        "character".to_owned()
    } else {
        slug
    };
    load_package_from_source(display_slug, &mut source)
}

/// Loads `model.yaml` and all cropped WebP layers from a character directory or `.gaksi` archive on disk.
pub fn load_package_from_path(path: &Path) -> Result<LoadedPackage, ModelError> {
    let slug = character_slug_from_path(path)
        .unwrap_or("character")
        .to_owned();
    if path.is_dir() {
        let mut source = DirSource(path.to_path_buf());
        load_package_from_source(slug, &mut source)
    } else if is_character_archive_path(path) {
        let mut source = ZipCharacterArchive::open_path(path)?;
        load_package_from_source(slug, &mut source)
    } else {
        let mut source = DirSource(path.to_path_buf());
        load_package_from_source(slug, &mut source)
    }
}

fn load_package_from_source(
    slug: String,
    source: &mut impl PackageSource,
) -> Result<LoadedPackage, ModelError> {
    let spec = source.read_model_spec()?;

    let mut seen_ids = HashSet::with_capacity(spec.parts.len());
    let mut sorted_specs = spec.parts.clone();
    sorted_specs.sort_by(|a, b| a.z.total_cmp(&b.z));

    let mut parts = Vec::with_capacity(sorted_specs.len());
    let mut head_base_rgba: Option<RgbaImage> = None;

    for part_spec in sorted_specs {
        if !seen_ids.insert(part_spec.id.clone()) {
            return Err(ModelError::DuplicatePartId { id: part_spec.id });
        }
        if !is_safe_relative_path(&part_spec.src) {
            return Err(ModelError::UnsafePartPath {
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

    Ok(LoadedPackage {
        slug,
        spec,
        parts,
        tray_icon_rgba,
    })
}

/// Official character archive extension. Contents are a zip archive.
pub const CHARACTER_ARCHIVE_EXT: &str = "gaksi";

/// Returns `true` if `path` uses the `.gaksi` extension, or the legacy `.zip` extension.
///
/// Matching is case-insensitive. `.gaksi` files are zip archives with a Gaksi-specific extension.
#[must_use]
pub fn is_character_archive_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case(CHARACTER_ARCHIVE_EXT) || ext.eq_ignore_ascii_case("zip")
    })
}

/// Derives the character slug from a character directory or `.gaksi` archive path.
#[must_use]
pub fn character_slug_from_path(path: &Path) -> Option<&str> {
    let name = if is_character_archive_path(path) {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.and_then(|s| s.to_str()).filter(|s| !s.is_empty())
}

/// Strips a trailing `.gaksi` or legacy `.zip` suffix from a file name, ignoring ASCII case.
#[must_use]
pub fn strip_character_archive_suffix(file_name: &str) -> &str {
    for suffix in [".gaksi", ".zip"] {
        if let Some(stripped) = strip_suffix_ignore_ascii_case(file_name, suffix) {
            return stripped;
        }
    }
    file_name
}

fn strip_suffix_ignore_ascii_case<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let start = name.len().checked_sub(suffix.len())?;
    let tail = name.get(start..)?;
    tail.eq_ignore_ascii_case(suffix).then_some(&name[..start])
}

/// Validates that `src` is a clean relative path without parent traversal or backslashes.
#[must_use]
pub fn is_safe_relative_path(src: &str) -> bool {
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

fn decode_rgba8_file(path: &Path) -> Result<RgbaImage, ModelError> {
    let reader = ImageReader::open(path)
        .map_err(|source| ModelError::Io {
            path: path.to_path_buf(),
            source,
        })?
        .with_guessed_format()
        .map_err(|source| ModelError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    let dyn_img = reader.decode().map_err(|source| ModelError::Image {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(dyn_img.into_rgba8())
}

fn decode_rgba8_bytes(bytes: &[u8], path: &Path) -> Result<RgbaImage, ModelError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|source| ModelError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    let dyn_img = reader.decode().map_err(|source| ModelError::Image {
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
