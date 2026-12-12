//! Resolve buffers once. After unpacking, compressed and plain files use the
//! same checked glTF accessors, skinning, material and animation paths.
use super::*;
use draco_gltf as codec;
use std::borrow::Cow;

fn compressed(ext: &str) -> bool {
    matches!(
        ext,
        codec::KHR_DRACO_MESH_COMPRESSION
            | codec::KHR_MESHOPT_COMPRESSION
            | codec::EXT_MESHOPT_COMPRESSION
    )
}

// Some exporters reserve 16 bytes for a rotation even after the accessor
// has been compressed to a normalized i16x4. The stream still has 8-byte
// elements. Shrink only that view, never shift the subsequent offsets.
fn unpad_rotations<'a>(root: &mut g::json::Root, data: &'a [u8]) -> Result<Cow<'a, [u8]>> {
    let mut changed = false;
    for view in &mut root.buffer_views {
        let Some(ext) = view.extensions.as_ref().and_then(|ext| {
            ext.others
                .get(codec::KHR_MESHOPT_COMPRESSION)
                .or_else(|| ext.others.get(codec::EXT_MESHOPT_COMPRESSION))
        }) else {
            continue;
        };
        if ext["filter"] == "QUATERNION"
            && ext["byteStride"] == 8
            && let Some(n) = ext["count"].as_u64().and_then(|n| n.checked_mul(16))
            && view.byte_length.0 == n
        {
            view.byte_length.0 /= 2;
            changed = true;
        }
    }
    if !changed {
        return Ok(Cow::Borrowed(data));
    }
    let json = serde_json::to_vec(root)?;
    if data.starts_with(b"glTF") {
        let mut glb = g::binary::Glb::from_slice(data)?;
        glb.json = Cow::Owned(json);
        Ok(Cow::Owned(glb.to_vec()?))
    } else {
        Ok(Cow::Owned(json))
    }
}

// Draco writes new accessors and redirects primitives to them. Mirror their
// data into the old declaration-only slots so the entire document (including
// otherwise unreferenced accessors) passes gltf-rs validation.
fn resolve_declarations(source: &g::json::Root, output: &mut g::json::Root) -> Result<()> {
    for (before, after) in source.meshes.iter().zip(&output.meshes) {
        for (src, dst) in before.primitives.iter().zip(&after.primitives) {
            let attributes = src
                .attributes
                .iter()
                .filter_map(|(key, attr)| dst.attributes.get(key).map(|new| (*attr, *new)));
            for (prev, new) in attributes.chain(src.indices.zip(dst.indices)) {
                let decl = output
                    .accessors
                    .get(prev.value())
                    .context("Ungültiger Draco-Accessor")?;
                if decl.buffer_view.is_none() && decl.sparse.is_none() {
                    output.accessors[prev.value()] = output
                        .accessors
                        .get(new.value())
                        .context("Draco-Daten fehlen")?
                        .clone();
                }
            }
        }
    }
    Ok(())
}

fn unpack(
    path: &Path,
    data: &[u8],
    source: &mut g::json::Root,
    draco: bool,
) -> Result<(g::json::Root, Vec<Vec<u8>>)> {
    let options = codec::ImportOptions {
        profile: codec::ValidationProfile::Gltf20,
        base_path: path.parent(),
        external_file_policy: codec::ExternalFilePolicy::ConfineToBase,
        // A tiny compressed stream can declare a very large fallback buffer.
        limits: codec::ResourceLimits {
            max_total_buffer_bytes: Some(2 * 1024 * 1024 * 1024),
            ..Default::default()
        },
        ..Default::default()
    };
    // Import resolves both variants of meshopt into the declared buffer views.
    let data = unpad_rotations(source, data)?;
    let mut import = codec::import_slice_with_options(&data, &options)
        .context("Komprimierte glTF-Geometrie konnte nicht gelesen werden")?;
    if draco {
        import
            .decompress_in_place()
            .context("Draco-Dekompression fehlgeschlagen")?;
    }
    let mut root = serde_json::from_slice(&import.document().to_json_bytes()?)?;
    if draco {
        resolve_declarations(source, &mut root)?;
    }
    Ok((root, import.resources.buffers))
}

pub(super) fn read(path: &Path, data: &[u8]) -> Result<(g::Document, Vec<Vec<u8>>)> {
    let (json, mut bin) = if data.starts_with(b"glTF") {
        let glb = g::binary::Glb::from_slice(data)?;
        (glb.json, glb.bin)
    } else {
        (Cow::Borrowed(data), None)
    };
    let mut root: g::json::Root = serde_json::from_slice(&json)?;
    let names = || root.extensions_used.iter().chain(&root.extensions_required);
    let decoded = if names().any(|e| compressed(e)) {
        let draco = names().any(|e| e == codec::KHR_DRACO_MESH_COMPRESSION);
        let (parsed, bytes) = unpack(path, data, &mut root, draco)?;
        root = parsed;
        root.extensions_required.retain(|ext| !compressed(ext));
        Some(bytes)
    } else {
        None
    };
    // Map alternative image sources to the ordinary glTF texture slot.
    // Prefer a supplied core fallback over an unsupported DDS variant.
    for texture in &mut root.textures {
        let Some(ext) = &texture.extensions else {
            continue;
        };
        let source = ext.others.get("EXT_texture_webp").or_else(|| {
            if texture.source.value() == u32::MAX as usize {
                ext.others.get("MSFT_texture_dds")
            } else {
                None
            }
        });
        if let Some(value) = source {
            let id = value["source"]
                .as_u64()
                .and_then(|i| u32::try_from(i).ok())
                .context("Ungültiger Bildverweis")?;
            texture.source = g::json::Index::new(id);
        }
    }
    root.extensions_required.retain(|name| {
        !matches!(
            name.as_str(),
            "KHR_mesh_quantization" | "EXT_texture_webp" | "MSFT_texture_dds"
        )
    });
    for name in &root.extensions_required {
        ensure!(
            g::json::extensions::ENABLED_EXTENSIONS.contains(&name.as_str()),
            "Die benötigte glTF-Erweiterung {name} wird nicht unterstützt."
        );
    }
    let doc = g::Document::from_json(root)?;
    let buffers = if let Some(buffers) = decoded {
        buffers
    } else {
        doc.buffers()
            .map(|b| match b.source() {
                g::buffer::Source::Bin => {
                    bin.take().map(Cow::into_owned).context("Binärdaten fehlen")
                }
                g::buffer::Source::Uri(uri) => images::read_uri(path, uri),
            })
            .collect::<Result<Vec<_>>>()?
    };
    for b in doc.buffers() {
        ensure!(
            buffers
                .get(b.index())
                .is_some_and(|bytes| bytes.len() >= b.length()),
            "Binärpuffer {} ist zu kurz.",
            b.index()
        );
    }
    Ok((doc, buffers))
}
