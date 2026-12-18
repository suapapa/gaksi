//! Shared character package parsing, in-memory/file `.zip` extraction, and WebP/PNG premultiplied decoding.

#![forbid(unsafe_code)]

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Component, Path, PathBuf};

use image::imageops::FilterType;
use image::{ImageReader, RgbaImage};
use ravatar_rig::{ModelSpec, PartSpec};
use ravatar_vrm::{Model3dSpec, VrmModelData, VrmaClip, parse_vrm_bytes, parse_vrma_bytes};
use thiserror::Error;

pub const MAX_ZIP_ENTRIES: usize = 4096;
pub const MAX_ZIP_YAML_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_ZIP_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_ZIP_VRM_BYTES: u64 = 128 * 1024 * 1024;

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

/// Decoded straight-alpha RGBA8 texture image extracted from a VRM binary or package.
#[derive(Clone, Debug)]
pub struct LoadedVrmImage {
    pub width: u32,
    pub height: u32,
    pub straight_rgba8: Vec<u8>,
}

/// Loaded 3D VRM avatar package (`.vrm` + optional `model3d.yaml` + `.vrma` clips + thumbnail).
#[derive(Clone, Debug)]
pub struct LoadedVrmPackage {
    pub slug: String,
    pub model: VrmModelData,
    pub spec: Option<Model3dSpec>,
    pub images: Vec<LoadedVrmImage>,
    pub motions: std::collections::BTreeMap<String, VrmaClip>,
    pub tray_icon_rgba: (u32, u32, Vec<u8>),
}

/// Unified dual-backend avatar container for both 2.5D layered characters and 3D VRM models.
#[derive(Clone, Debug)]
pub enum LoadedAvatar {
    Layered2D(Box<LoadedPackage>),
    Vrm3D(Box<LoadedVrmPackage>),
}

/// Errors produced while validating or decoding a character directory or `.zip` archive.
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

    #[error("VRM parse error: {0}")]
    Vrm(#[from] ravatar_vrm::VrmError),
}

/// Generic reader over a validated `.zip` character package (`BufReader<File>` or `Cursor<&[u8]>`).
pub struct ZipCharacterArchive<R: Read + Seek> {
    path: PathBuf,
    archive: zip::ZipArchive<R>,
    entries: HashMap<String, usize>,
}

impl ZipCharacterArchive<BufReader<std::fs::File>> {
    /// Opens and indexes a `.zip` character package from disk.
    pub fn open_path(path: &Path) -> Result<Self, ModelError> {
        let file = std::fs::File::open(path).map_err(|source| ModelError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::open_reader(BufReader::new(file), path)
    }
}

impl<R: Read + Seek> ZipCharacterArchive<R> {
    /// Opens and indexes a `.zip` character package from any seekable byte stream.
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

/// Loads `model.yaml` and all cropped WebP layers from an in-memory `.zip` byte slice (suitable for WASM).
pub fn load_package_from_zip_bytes(
    slug: impl Into<String>,
    bytes: &[u8],
) -> Result<LoadedPackage, ModelError> {
    let slug = slug.into();
    let label = if slug.is_empty() {
        PathBuf::from("archive.zip")
    } else {
        PathBuf::from(format!("{slug}.zip"))
    };
    let mut source = ZipCharacterArchive::open_reader(Cursor::new(bytes), label)?;
    let display_slug = if slug.is_empty() {
        "character".to_owned()
    } else {
        slug
    };
    load_package_from_source(display_slug, &mut source)
}

/// Loads `model.yaml` and all cropped WebP layers from a character directory or `.zip` archive on disk.
pub fn load_package_from_path(path: &Path) -> Result<LoadedPackage, ModelError> {
    let slug = character_slug_from_path(path)
        .unwrap_or("character")
        .to_owned();
    if path.is_dir() {
        let mut source = DirSource(path.to_path_buf());
        load_package_from_source(slug, &mut source)
    } else if is_zip_character_path(path) {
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

/// Returns `true` if `path` uses a `.vrm` extension (case-insensitive).
#[must_use]
pub fn is_vrm_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vrm"))
}

/// Returns `true` if `bytes` begins with the glTF 2.0 binary (`glTF`) header magic.
#[must_use]
pub fn is_glb_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"glTF"
}

fn is_vrm_filename(file_name: &str) -> bool {
    let lower = file_name.trim().to_ascii_lowercase();
    lower.ends_with(".vrm")
}

fn avatar_slug_from_name(file_name: &str) -> String {
    let base = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .trim();
    let stripped = [".zip", ".ZIP", ".vrm", ".VRM"]
        .iter()
        .find_map(|ext| base.strip_suffix(ext))
        .unwrap_or(base);
    if stripped.is_empty() {
        "character".to_owned()
    } else {
        stripped.to_owned()
    }
}

/// Parses standalone `.vrm` bytes plus optional `model3d.yaml` sidecar into a [`LoadedVrmPackage`].
pub fn load_vrm_from_bytes(
    slug: impl Into<String>,
    vrm_bytes: &[u8],
    spec: Option<Model3dSpec>,
) -> Result<LoadedVrmPackage, ModelError> {
    load_vrm_with_extras(
        slug,
        vrm_bytes,
        spec,
        None,
        std::collections::BTreeMap::new(),
    )
}

fn load_vrm_with_extras(
    slug: impl Into<String>,
    vrm_bytes: &[u8],
    spec: Option<Model3dSpec>,
    thumbnail_override: Option<RgbaImage>,
    motions: std::collections::BTreeMap<String, VrmaClip>,
) -> Result<LoadedVrmPackage, ModelError> {
    let slug_str = slug.into();
    let slug = if slug_str.is_empty() {
        "character".to_owned()
    } else {
        slug_str
    };
    let model = parse_vrm_bytes(vrm_bytes)?;

    let mut images = Vec::with_capacity(model.images.len());
    let mut embedded_thumb: Option<RgbaImage> = None;
    for (idx, img) in model.images.iter().enumerate() {
        let decoded = if img.bytes.is_empty() {
            None
        } else {
            decode_rgba8_bytes(&img.bytes, Path::new(&format!("vrm-image-{idx}"))).ok()
        };
        if model.meta.thumbnail_image == Some(idx) {
            embedded_thumb = decoded.clone();
        }
        match decoded {
            Some(rgba) => images.push(LoadedVrmImage {
                width: rgba.width(),
                height: rgba.height(),
                straight_rgba8: rgba.into_raw(),
            }),
            None => images.push(LoadedVrmImage {
                width: 1,
                height: 1,
                straight_rgba8: vec![255, 255, 255, 255],
            }),
        }
    }

    let tray_icon_rgba = build_vrm_tray_icon(thumbnail_override.or(embedded_thumb).as_ref());

    Ok(LoadedVrmPackage {
        slug,
        model,
        spec,
        images,
        motions,
        tray_icon_rgba,
    })
}

fn build_vrm_tray_icon(thumb: Option<&RgbaImage>) -> (u32, u32, Vec<u8>) {
    const ICON_SIZE: u32 = 44;
    if let Some(img) = thumb {
        let side = img.width().min(img.height()).max(1);
        let x0 = (img.width() - side) / 2;
        let y0 = (img.height() - side) / 2;
        let cropped = image::imageops::crop_imm(img, x0, y0, side, side).to_image();
        let resized = image::imageops::resize(&cropped, ICON_SIZE, ICON_SIZE, FilterType::Lanczos3);
        return (ICON_SIZE, ICON_SIZE, resized.into_raw());
    }
    let mut fallback = vec![0u8; (ICON_SIZE * ICON_SIZE * 4) as usize];
    for px in fallback.as_chunks_mut::<4>().0 {
        *px = [255, 125, 157, 255];
    }
    (ICON_SIZE, ICON_SIZE, fallback)
}

fn read_zip_entry_by_index<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    label: &Path,
    idx: usize,
    rel_path: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, ModelError> {
    let entry = archive.by_index(idx).map_err(|err| ModelError::Zip {
        path: label.to_path_buf(),
        message: format!("failed to open `{rel_path}` in archive: {err}"),
    })?;
    if entry.is_dir() || entry.is_symlink() {
        return Err(ModelError::Zip {
            path: label.to_path_buf(),
            message: format!("entry `{rel_path}` is not a regular file"),
        });
    }
    if entry.size() > max_bytes {
        return Err(ModelError::Zip {
            path: label.to_path_buf(),
            message: format!("entry `{rel_path}` exceeds maximum allowed size ({max_bytes} bytes)"),
        });
    }
    let cap = usize::try_from(entry.size().min(max_bytes)).unwrap_or(0);
    let mut buf = Vec::with_capacity(cap);
    entry
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|err| ModelError::Zip {
            path: label.to_path_buf(),
            message: format!("failed to read `{rel_path}` in archive: {err}"),
        })?;
    if (buf.len() as u64) > max_bytes {
        return Err(ModelError::Zip {
            path: label.to_path_buf(),
            message: format!("entry `{rel_path}` exceeds maximum allowed size ({max_bytes} bytes)"),
        });
    }
    Ok(buf)
}

/// Loads either a 2.5D layered character `.zip`, a 3D `model3d.yaml` `.zip`, or a standalone `.vrm`
/// binary from memory bytes (suitable for WASM drag-and-drop and network fetches).
pub fn load_avatar_from_bytes(file_name: &str, bytes: &[u8]) -> Result<LoadedAvatar, ModelError> {
    let slug = avatar_slug_from_name(file_name);
    if is_vrm_filename(file_name) || is_glb_magic(bytes) {
        let pkg = load_vrm_from_bytes(slug, bytes, None)?;
        return Ok(LoadedAvatar::Vrm3D(Box::new(pkg)));
    }

    let label = PathBuf::from(if file_name.trim().is_empty() {
        "archive.zip"
    } else {
        file_name
    });
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|err| ModelError::Zip {
        path: label.clone(),
        message: err.to_string(),
    })?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(ModelError::Zip {
            path: label,
            message: format!("archive exceeds maximum of {MAX_ZIP_ENTRIES} entries"),
        });
    }

    let mut all_files = HashMap::new();
    let mut model3d_candidates = Vec::new();
    let mut model2d_candidates = Vec::new();
    let mut vrm_candidates = Vec::new();

    for idx in 0..archive.len() {
        let Some(Ok(raw_name)) = archive.name_for_index(idx) else {
            continue;
        };
        let Some(segments) = normalize_zip_entry_path(raw_name.as_ref()) else {
            continue;
        };
        let key = segments.join("/");
        if let Entry::Vacant(vacant) = all_files.entry(key) {
            vacant.insert(idx);
            match segments.last().map(String::as_str) {
                Some("model3d.yaml") => model3d_candidates.push(segments),
                Some("model.yaml") => model2d_candidates.push(segments),
                Some(last)
                    if last.to_ascii_lowercase().ends_with(".vrm") && segments.len() <= 2 =>
                {
                    vrm_candidates.push(segments);
                }
                _ => {}
            }
        }
    }

    if model3d_candidates.len() == 1 {
        let cand = &model3d_candidates[0];
        let prefix = match cand.len() {
            1 => String::new(),
            2 => format!("{}/", cand[0]),
            _ => {
                return Err(ModelError::Zip {
                    path: label,
                    message:
                        "model3d.yaml must be at archive root or inside a single top-level folder"
                            .to_owned(),
                });
            }
        };
        let entries: HashMap<String, usize> = if prefix.is_empty() {
            all_files
        } else {
            all_files
                .into_iter()
                .filter_map(|(k, idx)| k.strip_prefix(&prefix).map(|rel| (rel.to_owned(), idx)))
                .collect()
        };

        let Some(&yaml_idx) = entries.get("model3d.yaml") else {
            return Err(ModelError::Zip {
                path: label,
                message: "missing model3d.yaml in archive".to_owned(),
            });
        };
        let yaml_bytes = read_zip_entry_by_index(
            &mut archive,
            &label,
            yaml_idx,
            "model3d.yaml",
            MAX_ZIP_YAML_BYTES,
        )?;
        let yaml_str = String::from_utf8(yaml_bytes).map_err(|err| ModelError::Zip {
            path: label.clone(),
            message: format!("model3d.yaml is not valid UTF-8: {err}"),
        })?;
        let spec = Model3dSpec::from_yaml_str(&yaml_str)?;

        if !is_safe_relative_path(&spec.vrm) {
            return Err(ModelError::UnsafePartPath {
                id: "vrm".to_owned(),
                src: spec.vrm,
            });
        }
        let vrm_rel = normalize_safe_relative_path(&spec.vrm).ok_or_else(|| ModelError::Zip {
            path: label.clone(),
            message: format!("invalid vrm path `{}`", spec.vrm),
        })?;
        let &vrm_idx = entries.get(&vrm_rel).ok_or_else(|| ModelError::Zip {
            path: label.clone(),
            message: format!("missing vrm entry `{vrm_rel}` in archive"),
        })?;
        let vrm_bytes =
            read_zip_entry_by_index(&mut archive, &label, vrm_idx, &vrm_rel, MAX_ZIP_VRM_BYTES)?;

        let thumb = spec.thumbnail.as_deref().and_then(|thumb_rel| {
            let key = normalize_safe_relative_path(thumb_rel)?;
            let &idx = entries.get(&key)?;
            let bytes =
                read_zip_entry_by_index(&mut archive, &label, idx, thumb_rel, MAX_ZIP_IMAGE_BYTES)
                    .ok()?;
            decode_rgba8_bytes(&bytes, &label.join(thumb_rel)).ok()
        });

        let mut motions = std::collections::BTreeMap::new();
        for motion in &spec.motions {
            if let Some(key) = normalize_safe_relative_path(&motion.src)
                && let Some(&m_idx) = entries.get(&key)
                && let Ok(m_bytes) = read_zip_entry_by_index(
                    &mut archive,
                    &label,
                    m_idx,
                    &motion.src,
                    MAX_ZIP_VRM_BYTES,
                )
                && let Ok(clip) = parse_vrma_bytes(&m_bytes)
            {
                motions.insert(motion.id.clone(), clip);
            }
        }

        let pkg = load_vrm_with_extras(slug, &vrm_bytes, Some(spec), thumb, motions)?;
        return Ok(LoadedAvatar::Vrm3D(Box::new(pkg)));
    }

    if model2d_candidates.len() == 1 {
        let pkg = load_package_from_zip_bytes(slug, bytes)?;
        return Ok(LoadedAvatar::Layered2D(Box::new(pkg)));
    }

    if vrm_candidates.len() == 1 {
        let rel = vrm_candidates[0].join("/");
        let &vrm_idx = all_files.get(&rel).ok_or_else(|| ModelError::Zip {
            path: label.clone(),
            message: format!("missing vrm entry `{rel}` in archive"),
        })?;
        let vrm_bytes =
            read_zip_entry_by_index(&mut archive, &label, vrm_idx, &rel, MAX_ZIP_VRM_BYTES)?;
        let pkg = load_vrm_from_bytes(slug, &vrm_bytes, None)?;
        return Ok(LoadedAvatar::Vrm3D(Box::new(pkg)));
    }

    Err(ModelError::Zip {
        path: label,
        message: "archive does not contain a unique model.yaml, model3d.yaml, or .vrm file"
            .to_owned(),
    })
}

/// Loads either a 2.5D character or a 3D VRM character from a directory, `.vrm` file, or `.zip` archive on disk.
pub fn load_avatar_from_path(path: &Path) -> Result<LoadedAvatar, ModelError> {
    let slug = character_slug_from_path(path)
        .unwrap_or("character")
        .to_owned();
    if path.is_file() {
        let bytes = std::fs::read(path).map_err(|source| ModelError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("character");
        return load_avatar_from_bytes(name, &bytes);
    }

    let model3d_path = path.join("model3d.yaml");
    if model3d_path.is_file() {
        let raw = std::fs::read_to_string(&model3d_path).map_err(|source| ModelError::Io {
            path: model3d_path.clone(),
            source,
        })?;
        let spec = Model3dSpec::from_yaml_str(&raw)?;
        if !is_safe_relative_path(&spec.vrm) {
            return Err(ModelError::UnsafePartPath {
                id: "vrm".to_owned(),
                src: spec.vrm,
            });
        }
        let vrm_path = path.join(&spec.vrm);
        let vrm_bytes = std::fs::read(&vrm_path).map_err(|source| ModelError::Io {
            path: vrm_path,
            source,
        })?;
        let thumb = spec
            .thumbnail
            .as_deref()
            .filter(|t| is_safe_relative_path(t))
            .and_then(|t| decode_rgba8_file(&path.join(t)).ok());
        let mut motions = std::collections::BTreeMap::new();
        for motion in &spec.motions {
            if is_safe_relative_path(&motion.src)
                && let Ok(m_bytes) = std::fs::read(path.join(&motion.src))
                && let Ok(clip) = parse_vrma_bytes(&m_bytes)
            {
                motions.insert(motion.id.clone(), clip);
            }
        }
        let pkg = load_vrm_with_extras(slug, &vrm_bytes, Some(spec), thumb, motions)?;
        return Ok(LoadedAvatar::Vrm3D(Box::new(pkg)));
    }

    if path.join("model.yaml").is_file() {
        let pkg = load_package_from_path(path)?;
        return Ok(LoadedAvatar::Layered2D(Box::new(pkg)));
    }

    if path.is_dir()
        && let Ok(read_dir) = std::fs::read_dir(path)
    {
        let mut vrms: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_vrm_path(p))
            .collect();
        vrms.sort();
        if vrms.len() == 1 {
            let vrm_bytes = std::fs::read(&vrms[0]).map_err(|source| ModelError::Io {
                path: vrms[0].clone(),
                source,
            })?;
            let pkg = load_vrm_from_bytes(slug, &vrm_bytes, None)?;
            return Ok(LoadedAvatar::Vrm3D(Box::new(pkg)));
        }
    }

    let pkg = load_package_from_path(path)?;
    Ok(LoadedAvatar::Layered2D(Box::new(pkg)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vrm_fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../ravatar-vrm/tests/fixtures")
            .join(name)
    }

    #[test]
    fn loads_standalone_vrm1_and_vrm0_fixtures() {
        for name in ["minimal_humanoid_vrm1.vrm", "minimal_humanoid_vrm0.vrm"] {
            let path = vrm_fixture(name);
            let avatar = load_avatar_from_path(&path).expect("load VRM from disk");
            let LoadedAvatar::Vrm3D(pkg) = avatar else {
                panic!("expected LoadedAvatar::Vrm3D for {name}");
            };
            assert_eq!(pkg.images.len(), 1);
            assert_eq!(pkg.images[0].width, 1);
            assert_eq!(pkg.images[0].height, 1);
            assert_eq!(pkg.tray_icon_rgba.0, 44);
            assert_eq!(pkg.tray_icon_rgba.1, 44);

            let bytes = std::fs::read(&path).expect("read fixture bytes");
            let from_bytes = load_avatar_from_bytes("dropped.bin", &bytes).expect("glb magic");
            assert!(matches!(from_bytes, LoadedAvatar::Vrm3D(_)));
        }
    }

    #[test]
    fn loads_model3d_zip_package_from_bytes() {
        let vrm_bytes = std::fs::read(vrm_fixture("minimal_humanoid_vrm1.vrm")).expect("read vrm1");
        let yaml_str =
            std::fs::read_to_string(vrm_fixture("sample_model3d.yaml")).expect("read yaml");
        let vrma_bytes = std::fs::read(vrm_fixture("wave.vrma")).expect("read vrma");

        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut zip_buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("demo-3d/model3d.yaml", opts).unwrap();
            std::io::Write::write_all(&mut zw, yaml_str.as_bytes()).unwrap();
            zw.start_file("demo-3d/minimal_humanoid_vrm1.vrm", opts)
                .unwrap();
            std::io::Write::write_all(&mut zw, &vrm_bytes).unwrap();
            zw.start_file("demo-3d/wave.vrma", opts).unwrap();
            std::io::Write::write_all(&mut zw, &vrma_bytes).unwrap();
            zw.finish().unwrap();
        }

        let avatar = load_avatar_from_bytes("demo-3d.zip", zip_buf.get_ref()).expect("load 3d zip");
        let LoadedAvatar::Vrm3D(pkg) = avatar else {
            panic!("expected Vrm3D");
        };
        assert_eq!(pkg.slug, "demo-3d");
        assert!(pkg.spec.is_some());
        assert!(pkg.motions.contains_key("wave"));
    }
}
