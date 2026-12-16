use super::*;
use crate::model::ImageInfo;
use image::ImageFormat;
use std::io::{ErrorKind, Write};
use tempfile::NamedTempFile;

#[derive(Clone, Copy)]
pub(super) enum Request {
    One(usize),
    All,
}

// Image names come from the model. Never interpret them as destination paths.
pub(super) fn export_name(name: &str, index: usize, format: ImageFormat) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = match leaf.rsplit_once('.') {
        Some((stem, ext)) if ImageFormat::from_extension(ext).is_some() => stem,
        _ => leaf,
    };
    let mut safe = String::new();
    for c in stem.chars() {
        if safe.len() + c.len_utf8() > 200 {
            break;
        }
        safe.push(if c.is_control() || "<>:\"|?*".contains(c) {
            '_'
        } else {
            c
        });
    }
    let stem = safe.trim_matches([' ', '.']);
    let device = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || device
            .strip_prefix("COM")
            .or_else(|| device.strip_prefix("LPT"))
            .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s));
    let ext = format.extensions_str()[0];
    if stem.is_empty() || reserved {
        format!("Texture {}.{ext}", index + 1)
    } else {
        format!("{stem}.{ext}")
    }
}

fn stage(dir: &Path, bytes: &[u8]) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    Ok(file)
}

fn save_unique(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = stage(dir, bytes)?;
    let (stem, ext) = name.rsplit_once('.').context("Missing texture extension")?;
    let mut path = dir.join(name);
    let mut suffix = 2;
    loop {
        match file.persist_noclobber(&path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {
                file = e.file;
                path = dir.join(format!("{stem}_{suffix}.{ext}"));
                suffix += 1;
            }
            Err(e) => return Err(e.error.into()),
        }
    }
}

impl Request {
    fn choose(self, model: &Model, frame: &eframe::Frame) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_directory(model.path.parent()?);
        match self {
            Self::One(index) => {
                let info = model.scene.images.get(index)?;
                let format = info.original.as_ref()?.format;
                dialog
                    .set_title("Export texture")
                    .set_file_name(export_name(&info.name, index, format))
                    .add_filter(format!("{format:?} image"), format.extensions_str())
                    .save_file()
            }
            Self::All => dialog
                .set_title("Export all textures to folder")
                .pick_folder(),
        }
    }

    fn write(self, images: &[ImageInfo], path: &Path) -> Result<String> {
        if let Self::One(index) = self {
            let original = images
                .get(index)
                .and_then(|i| i.original.as_ref())
                .context("Texture is unavailable.")?;
            ensure!(
                ImageFormat::from_path(path).ok() == Some(original.format),
                "Choose a file name ending in .{}.",
                original.format.extensions_str()[0]
            );
            stage(
                path.parent().context("Missing destination folder")?,
                original.bytes(),
            )?
            .persist(path)?;
            return Ok(format!("Exported · {}", model::filename(path)));
        }

        let mut count = 0;
        for (index, info) in images.iter().enumerate() {
            let Some(original) = &info.original else {
                continue;
            };
            let name = export_name(&info.name, index, original.format);
            save_unique(path, &name, original.bytes())
                .with_context(|| format!("Exported {count} before failing to save {name}"))?;
            count += 1;
        }
        let noun = if count == 1 { "texture" } else { "textures" };
        let mut message = format!("Exported {count} {noun}");
        if count < images.len() {
            message += &format!(" · {} unavailable", images.len() - count);
        }
        Ok(message)
    }
}

impl App {
    pub(super) fn export_textures(&mut self, frame: &eframe::Frame, request: Request) {
        let Some(doc) = &self.document else { return };
        if self.exporting.is_some() {
            return;
        }
        let choose = || request.choose(&doc.model, frame);
        #[cfg(feature = "ui-smoke")]
        let choose = || match &self.smoke {
            Some(smoke) => smoke.destination(request),
            None => choose(),
        };
        let path = choose();
        self.last_frame = Instant::now();
        let Some(path) = path else { return };
        let scene = doc.model.scene.clone();
        self.toast = None;
        self.exporting = Some(std::thread::spawn(move || {
            request
                .write(&scene.images, &path)
                .with_context(|| format!("Could not export to {}", path.display()))
        }));
    }

    pub(super) fn poll_export(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.exporting else { return };
        if !job.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        match self.exporting.take().unwrap().join() {
            Ok(Ok(message)) => self.toast = Some((Instant::now(), message)),
            Ok(Err(err)) => self.error = Some(format!("{err:#}")),
            Err(_) => self.error = Some("Texture export interrupted.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::ImageEncoder;
    use serde_json::json;
    use std::fs;

    #[test]
    fn texture_names_are_safe_and_follow_the_detected_format() {
        let name = |s| export_name(s, 1, ImageFormat::Jpeg);
        assert_eq!(name(r"..\../Maps\Flügel.001.png"), "Flügel.001.jpg");
        assert_eq!(name("A:B?<C>|*"), "A_B__C___.jpg");
        for s in ["", "..", "aux.jpg", "COM1.linen", "LPT2", "../NUL.png"] {
            assert_eq!(name(s), "Texture 2.jpg");
        }
        assert!(name(&"ä".repeat(220)).len() <= 204);
    }

    #[test]
    fn export_preserves_source_bytes_and_skips_missing_or_shared_slots() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(
            &[22, 44, 66, 128],
            1,
            1,
            image::ExtendedColorType::Rgba8,
        )?;
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).write_image(
            &[100, 145, 210],
            1,
            1,
            image::ExtendedColorType::Rgb8,
        )?;
        let data = json!({
            "asset":{"version":"2.0"},
            "buffers":[{"uri":"data:application/octet-stream;base64,AAAAAAAAAAAAAAAA","byteLength":12}],
            "bufferViews":[{"buffer":0, "byteLength":12}],
            "accessors":[{"bufferView":0,"type":"VEC3","componentType":5126,"count":1,"min":[0,0,0],"max":[0,0,0]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0,"mode":0}]}],
            "nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],
            "images":[
                {"name":"../wood.png","uri":format!("data:image/png;base64,{}", STANDARD.encode(&png))},
                {"name":"wood","uri":"outside.png"},
                {"name":"cloth","uri":"external.jpg"},
                {"uri":"missing.png"}
            ],
            "textures":[{"source":0}],
            "materials":[{"occlusionTexture":{"index":0},"pbrMetallicRoughness":{"metallicRoughnessTexture":{"index":0}}}]
        });
        fs::write(dir.join("outside.png"), &png)?;
        fs::write(dir.join("external.jpg"), &jpeg)?;
        let model = dir.join("test.gltf");
        fs::write(&model, serde_json::to_vec(&data)?)?;
        let mut m = Model::open(&model, &|_, _| {})?;
        m.pixels.clear(); // Same lifetime as after the renderer uploads the textures.
        let images = &m.scene.images;
        assert_eq!(m.scene.loaded_images(), 3);
        let out = dir.join("out");
        fs::create_dir(&out)?;
        fs::write(out.join("wood.png"), b"keep")?;
        let status = Request::All.write(images, &out)?;
        assert_eq!(status, "Exported 3 textures · 1 unavailable");
        assert_eq!(fs::read(out.join("wood.png"))?, b"keep");
        assert_eq!(fs::read(out.join("wood_2.png"))?, png);
        assert_eq!(fs::read(out.join("wood_3.png"))?, png);
        assert_eq!(fs::read(out.join("cloth.jpg"))?, jpeg);
        assert_eq!(fs::read_dir(&out)?.count(), 4);
        assert!(!dir.join("wood.png").exists());
        let single = out.join("choice.png");
        assert!(Request::One(3).write(images, &single).is_err());
        assert!(Request::One(2).write(images, &single).is_err());
        assert!(!single.exists());
        Request::One(0).write(images, &single)?;
        assert_eq!(fs::read(single)?, png);
        Ok(())
    }
}
