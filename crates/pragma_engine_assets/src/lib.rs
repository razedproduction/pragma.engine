//! Bounded project import and base color decoding for the engine.
#![forbid(unsafe_code)]
use assets::*;
pub use pragma_assets as assets;
// Expand color channels on the executor before publishing to the render system.
/// PNG decoder for RGBA uploads.
#[derive(Debug)]
pub struct BaseColor;
impl Loader for BaseColor {
    type Output = Image;
    fn extensions(&self) -> &[&str] {
        Png.extensions()
    }
    fn sniff(&self, header: &[u8]) -> bool {
        Png.sniff(header)
    }
    fn decode(&self, b: &[u8], cx: &LoadCx<'_>) -> Result<Image, Stage> {
        let mut image = Png.decode(b, cx)?;
        match (image.depth, image.color) {
            (BitDepth::Eight, ColorType::Rgba) => (),
            (BitDepth::Eight, ColorType::Rgb) => {
                let n = image
                    .bytes
                    .as_chunks::<3>()
                    .0
                    .len()
                    .checked_mul(4)
                    .ok_or(Stage::Validate)?;
                if n > cx
                    .config()
                    .max_decoded_bytes
                    .saturating_sub(image.bytes.len())
                {
                    return Err(Stage::Validate);
                }
                let mut rgba = Vec::with_capacity(n);
                for pixel in image.bytes.as_chunks::<3>().0 {
                    rgba.extend_from_slice(pixel);
                    rgba.push(255)
                }
                image.bytes = rgba;
                image.color = ColorType::Rgba;
            }
            _ => return Err(Stage::Validate),
        }
        Ok(image)
    }
}

/// Failure to stage a static model and its external files.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ImportError {
    /// A native or virtual file name cannot be represented in the project.
    #[error("invalid project path or unsupported model extension")]
    Path,
    /// The loader rejected a document or its references.
    #[error("glTF import failed at {0:?}")]
    Model(Stage),
    /// A required file could not be read or written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Every candidate name is in use.
    #[error("too many project name conflicts")]
    Conflict,
}

fn read_file(
    dir: &DirectorySource,
    path: &Path,
    limits: &mut ServerConfig,
) -> Result<Vec<u8>, ImportError> {
    let bytes = dir
        .read(path, limits.max_decoded_bytes.min(limits.max_file_bytes))
        .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.name())))?;
    limits.max_decoded_bytes = limits.max_decoded_bytes.saturating_sub(bytes.len());
    Ok(bytes)
}

/// Validate and copy a static model into an exclusive project directory.
/// Call on the blocking pool. Returns the project-relative VFS path and decoded scene.
pub fn copy_model(
    root: &std::path::Path,
    file: &std::path::Path,
) -> Result<(String, GltfScene), ImportError> {
    use std::{fs, io::Write};
    let config = ServerConfig::default();
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(ImportError::Path)?;
    let stem = file
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or(ImportError::Path)?;
    let path = Path::new(&format!("/{name}")).map_err(|_| ImportError::Path)?;
    if !matches!(path.extension(), Some("gltf" | "glb")) {
        return Err(ImportError::Path);
    }
    Path::new(&format!("/assets/{stem}/{name}")).map_err(|_| ImportError::Path)?;
    let dir = DirectorySource::new(file.canonicalize()?.parent().ok_or(ImportError::Path)?);
    let mut remaining = config;
    let bytes = read_file(&dir, &path, &mut remaining)?;
    let paths = Gltf
        .dependencies(&bytes, &LoadCx::new(&path, &config, &[]))
        .map_err(ImportError::Model)?;
    let buffers = paths
        .iter()
        .map(|p| read_file(&dir, p, &mut remaining))
        .collect::<Result<Vec<_>, _>>()?;
    let scene = Gltf
        .decode(&bytes, &LoadCx::new(&path, &remaining, &buffers))
        .map_err(ImportError::Model)?;
    let assets = root.join("assets");
    fs::create_dir_all(&assets)?;
    if !assets.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(ImportError::Path);
    }
    for i in 0..10000 {
        let folder = if i == 0 {
            stem.to_owned()
        } else {
            format!("{stem}-{i}")
        };
        let dest = assets.join(&folder);
        match fs::create_dir(&dest) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
        let write = |p: &Path, data: &[u8]| -> std::io::Result<()> {
            let target = dest.join(p.name().trim_start_matches('/'));
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::File::create_new(target)?.write_all(data)
        };
        let result = (|| {
            write(&path, &bytes)?;
            let mut seen = std::collections::BTreeSet::new();
            for (p, b) in paths.iter().zip(&buffers) {
                if seen.insert(p.name()) {
                    write(p, b)?;
                }
            }
            for p in &scene.images {
                if seen.insert(p.name()) {
                    write(p, &read_file(&dir, p, &mut remaining)?)?;
                }
            }
            Ok::<_, ImportError>(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(dest);
            return Err(e);
        }
        return Ok((format!("/assets/{folder}/{name}"), scene));
    }
    Err(ImportError::Conflict)
}
