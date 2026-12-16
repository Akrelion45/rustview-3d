use super::*;
use anyhow::anyhow;
use base64::Engine;
use image::{ImageFormat, ImageReader, RgbaImage};
use rayon::prelude::*;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

pub enum Source<'a> {
    Bytes(&'a [u8]),
    Uri(&'a str),
    File(&'a str, &'a [PathBuf]),
    Local(PathBuf),
}

pub struct Input<'a> {
    pub name: String,
    pub source: Source<'a>,
}

pub(super) fn local_file(model: &Path, name: &str) -> Result<PathBuf> {
    let dir = model.parent().unwrap_or_else(|| Path::new("."));
    let name = name.replace('\\', "/");
    let leaf = name.rsplit('/').next().unwrap_or("");
    ensure!(!leaf.is_empty(), "Empty file name");
    let mut candidates = Vec::new();
    if !name.starts_with('/') && !name.contains(':') {
        candidates.push(dir.join(&name));
    }
    candidates.push(dir.join(leaf));
    for sub in ["Textures", "textures", "texture", "maps"] {
        candidates.push(dir.join(sub).join(leaf));
    }
    candidates.push(model.with_extension("fbm").join(leaf));
    for path in candidates {
        if path.is_file() {
            return Ok(path);
        }
    }
    bail!("File not found · {leaf}")
}

fn relative_file(model: &Path, name: &str) -> Result<Vec<u8>> {
    let path = local_file(model, name)?;
    std::fs::read(&path).with_context(|| format!("Could not read {}", path.display()))
}

pub fn read_uri(model: &Path, uri: &str) -> Result<Vec<u8>> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (header, bytes) = data.split_once(',').context("Invalid data URI")?;
        let decoded = percent_encoding::percent_decode_str(bytes).collect::<Vec<_>>();
        return if header.ends_with(";base64") {
            Ok(base64::engine::general_purpose::STANDARD.decode(decoded)?)
        } else {
            Ok(decoded)
        };
    }
    ensure!(
        !uri.contains("://") && !uri.starts_with("//"),
        "Network resources are not loaded."
    );
    relative_file(
        model,
        &percent_encoding::percent_decode_str(uri).decode_utf8()?,
    )
}

fn decode(name: &str, data: &[u8]) -> Result<RgbaImage> {
    let format = image::guess_format(data)
        .ok()
        .or_else(|| ImageFormat::from_path(name).ok())
        .context("Unknown image format")?;
    let reader = ImageReader::with_format(Cursor::new(data), format);
    Ok(reader.decode()?.into_rgba8())
}

fn read(model: &Path, input: &Input<'_>) -> Result<RgbaImage> {
    match input.source {
        Source::Bytes(data) => decode(&input.name, data),
        Source::Uri(uri) => decode(&input.name, &read_uri(model, uri)?),
        Source::Local(ref path) => decode(&input.name, &std::fs::read(path)?),
        Source::File(path, libraries) => {
            // Wavefront texture paths are typically relative to the .mtl.
            for library in libraries {
                if let Ok(bytes) = relative_file(library, path) {
                    return decode(path, &bytes);
                }
            }
            decode(path, &relative_file(model, path)?)
        }
    }
}

pub fn load(
    model: &Path,
    inputs: Vec<Input<'_>>,
    scene: &mut Scene,
    progress: Progress<'_>,
) -> Vec<Option<RgbaImage>> {
    let total = inputs.len();
    let done = AtomicUsize::new(0);
    let results = inputs
        .into_par_iter()
        .map(|input| {
            let embedded = matches!(input.source, Source::Bytes(_))
                || matches!(input.source,Source::Uri(uri) if uri.starts_with("data:"));
            let mut info = ImageInfo {
                name: input.name.clone(),
                width: 0,
                height: 0,
                embedded,
                transparent: false,
                preview: RgbaImage::default(),
            };
            let result = read(model, &input).and_then(|pixels| {
                if pixels.is_empty() {
                    return Err(anyhow!("Empty texture"));
                }
                info.width = pixels.width();
                info.height = pixels.height();
                info.transparent = pixels.as_raw().chunks_exact(4).any(|p| p[3] != 255);
                let scale = 96. / info.width.max(info.height) as f32;
                info.preview = image::imageops::thumbnail(
                    &pixels,
                    ((info.width as f32 * scale) as u32).max(1),
                    ((info.height as f32 * scale) as u32).max(1),
                );
                Ok(pixels)
            });
            let i = done.fetch_add(1, Ordering::Relaxed) + 1;
            progress(
                &format!("Loading textures  ·  {i} / {total}"),
                0.3 + 0.6 * i as f32 / total as f32,
            );
            (info, result)
        })
        .collect::<Vec<_>>();
    results
        .into_iter()
        .map(|(info, result)| {
            if let Err(e) = &result {
                scene.warnings.push(format!("{} – {e:#}", info.name));
            }
            scene.images.push(info);
            result.ok()
        })
        .collect()
}
