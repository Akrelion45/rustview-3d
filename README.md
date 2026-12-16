# RustView

A lightweight desktop viewer built in Rust. Open a model, inspect its meshes and textures, and play animations from the model or nearby files. Models stay on your machine.

![RustView showing the Bend animation of the included Flex model](docs/RustView.png)

| Format | What you can inspect |
| --- | --- |
| FBX | Binary and ASCII scenes, materials, skeletons, embedded and separate animation stacks |
| GLB and glTF 2.0 | Scenes, PBR materials, skins, morph targets, embedded and separate animations, points |
| Wavefront OBJ | Static meshes, MTL material libraries and texture maps |
| STL | Binary and ASCII triangle meshes |
| PLY | ASCII and binary meshes or point clouds with vertex colors |

## Open a model

On Windows, start **RustView.exe** and drop a file or folder into the window. You can also use **Open** or press **Ctrl+O**. On startup, RustView looks for supported files next to the executable, then in the working directory. In a folder it prefers the first model with geometry over a standalone animation file. Open an animation file directly to inspect its skeleton.

Try [Flex.fbx](tests/fixtures/Flex.fbx) and [Flex.glb](tests/fixtures/Flex.glb) to compare the same animated object across formats. Use **Page Up** and **Page Down** to cycle between files in the folder. The [external glTF example](tests/fixtures/external) needs both files in the same folder.

The first animation plays automatically. Select another clip on the right, drag the playhead to scrub, or step through the animation one frame at a time. Click the figure next to **Animations** for the rest pose. On a static model, **Space** toggles the turntable.

### Separate animation files

Open [Display.fbx](tests/fixtures/linked/Display.fbx) with [Motion bank.fbx](tests/fixtures/linked/Motion%20bank.fbx) beside it. The first file contains the skinned mesh and the second contains Bend and Orbit. Both clips play on the mesh. No filename prefix is required.

RustView checks the model folder and one level of common animation folders (`Anim`, `Anims`, `Animation`, `Animations`, `Motion`, `Motions`, `Actions`, `Clips`, `Takes`). Only files without their own meshes can supply clips. FBX models use FBX animations. GLB and glTF models can use either GLB or glTF animations, including exports with just the node hierarchy and transform channels.

All named bones, their parent chains and local rest transforms must match. Bone order and namespaces may differ. RustView uses filenames and take names to break ties between identical rigs and skips ambiguous matches. Single-bone rigs also need a shared name hint. This feature does not retarget different skeletons.

Embedded clips keep their order. When only linked clips are available, an Idle take plays first if present. The link icon above the clip list shows the source file. Search by animation name or filename and hover over any clip to see the original take name. Press **F5** after adding or replacing a file. JSON scans distinguish embedded and linked clips and include the source filename and original take name.

If two clips have the same display name, RustView adds the source path to the later one. On Windows, RustView loads installed Chinese, Japanese and Korean system fonts on demand for asset names.

## Inspect a scene

- **Model** shows rest dimensions in meters, geometry counts, bones, materials and animation clips.
- **Scene** lets you find, hide and frame individual meshes or inspect the skeleton.
- **Materials** shows texture previews, resolutions and channel assignments. Hover over the warning icon in the status bar to see any load errors.
- **View controls** switch between material, clay, base color and normals. Toggle the wireframe or skeleton, adjust the lighting, then save a PNG or a JSON report.

RustView counts FBX control points, glTF positions per mesh primitive and three corners per STL facet. UV seams and material boundaries can increase the vertex count. Dimensions and camera framing use only vertices referenced by the geometry. The triangle count reflects triangulated geometry. Mesh instances are counted once per scene node. Point clouds have a separate point count and an adjustable point size in the view settings.

### Export textures

Open **Materials**, expand a material and right-click a texture preview or its row. Choose **Export** to save that image in its original format and resolution. Right-clicking a material with a base color preview selects that image directly.

Choose **Export all** or click the download icon beside **Materials** to save all loaded images to a folder. This includes embedded and external textures, even when the material list is filtered. Each image entry is saved once, with packed channels kept together. RustView skips missing images and adds a number to filenames that already exist in the folder.

## Controls

| Input | Action |
| --- | --- |
| Left drag | Orbit |
| Right or middle drag | Pan |
| Scroll wheel · Double-click | Zoom to the pointer · Set the orbit center on a surface |
| F · R | Fit visible parts · Reset the view |
| 1 · 3 · 7 | Front · Right · Top |
| O · T | Switch projection · Toggle turntable |
| G · W · B | Grid · Wireframe · Skeleton |
| Space · L | Play or pause · Loop |
| ↑ / ↓ · ← / → | Switch clips · Step one frame |
| Home · End | First frame · Last frame |
| Ctrl+O · Ctrl+Shift+O | Open file · Open folder |
| Page Up / Page Down · F5 | Switch file · Reload |
| Ctrl+S · Ctrl+Shift+S | Save PNG · Save JSON |
| Tab · F11 · F1 | Sidebar · Model only · Controls |

## Build from source

Use Rust 1.90 or later, a C compiler for ufbx and a graphics driver with OpenGL 3.3 support. On Windows x64, install the MSVC Rust toolchain, Visual Studio C++ Build Tools and a Windows SDK. The viewer and its tests run without Blender.

```powershell
cargo build --release --locked
.\target\release\rustview.exe .\tests\fixtures\Flex.glb
```

### Portable Windows build

The optional packaging script uses Python 3.9 or later and its standard library. Close the copy of RustView in the project folder before replacing it.

```powershell
python .\scripts\package_windows.py
```

This builds **RustView.exe** with the C runtime linked statically and creates **RustView-Windows-x64.zip**. The archive includes the viewer, this guide, animated and static Flex examples and license notices. The script packages an explicit list of files.

## Command line

Scanning runs without a graphics window. When invoking the Windows GUI executable in PowerShell, piping to `Out-Null` makes the shell wait for completion.

```powershell
$viewer = ".\target\release\rustview.exe"
& $viewer --scan .\tests\fixtures\Flex.fbx .\target\Flex.json | Out-Null
& $viewer --scan .\tests\fixtures .\target\Folder.scan.json | Out-Null
& $viewer .\tests\fixtures\Flex.glb --clip Bend --time 0.5 --only-model --screenshot .\target\Flex.png | Out-Null
& $viewer .\tests\fixtures\linked\Display.fbx --clip Orbit --time 1.5 --screenshot .\target\Linked.png | Out-Null
```

A folder scan lists only the supported files directly in that directory. Clips found in animation subfolders appear under their matching models. The JSON contains a summary and one entry per file. A file that fails to load gets an error entry. The scan continues and exits with code 1 if any file failed. Missing textures generate warnings. Mesh, material and image indices are zero-based.

`--clip` takes a displayed name, an original take name, a unique suffix such as `Idle`, a zero-based index or `rest`. `--time` is measured in seconds. Other options include `--front`, `--zoom 1.5`, `--focus MeshName`, `--bones`, `--wire` and `--size 1280x800`. Screenshots require a graphical session. Window dimensions depend on display size and scaling.

## Tests

```powershell
cargo fmt --check
cargo clippy --locked --release --all-features --all-targets -- -D warnings
cargo test --locked --release
```

The [animated Flex fixtures](tests/fixtures) have six bones and two clips. The tests compare ten poses in each of seven variants, including separate FBX files, with measurements from Blender. The Draco and Meshopt versions use measurements from the corresponding reimported file to account for lossy compression. All 70 bounding box comparisons use a tolerance of 0.01 mm. Tests for split glTF files compare the joint matrices of every frame with the embedded version. The [static exports](tests/fixtures/static) use frame 15 of Bend as a common reference.

An optional test drives the application's own window and writes screenshots to `target/`. Run it at the default window size on a display with at least 1360 × 860 logical pixels of usable space.

```powershell
$env:RUSTVIEW_SMOKE = "1"
try {
    cargo run --release --locked --features ui-smoke -- tests/fixtures/Flex.fbx
} finally {
    Remove-Item Env:\RUSTVIEW_SMOKE
}
```

To exercise both export menu actions, also set `RUSTVIEW_SMOKE_TEXTURES` to a textured model path for the test. The first material should have a base color and a PNG normal map, and image names should be unique. The test substitutes a temporary directory for the file dialogs and compares the exported files with the original image bytes.

## Format notes

The glTF importer supports Draco, Meshopt (EXT and KHR), quantized attributes, morph targets and WebP textures. It shows the default scene and uses up to two UV sets. External buffers and textures must be available locally. Files that require BasisU/KTX2 textures are currently unsupported.

Studio lighting and nonstandard FBX material properties can differ from the authoring application. RustView treats transparency in FBX base color textures as a cutout mask.

For FBX meshes with UVs and no texture links on a material, RustView looks for PNGs beside the model or in its local texture folders, including `Textures/`. A slot named `M_OakCoat_Trim` or `MI_OakCoat_Trim` uses `T_OakCoat_Trim_BC.png`. In an `Oak/` folder it can also use the shared `T_Oak_Trim_BC.png` if the exact match is absent. Matching `_N.png` (normal) and `_ORM.png` (red occlusion, green roughness, blue metalness) are optional and must sit beside the matching base color. Explicit FBX links always take priority.

For OBJ and PLY, RustView assumes meters and a Y-up coordinate system. For STL it assumes millimeters and Z-up, then converts to meters and Y-up for display and reporting. Check your export settings if a model appears rotated or its dimensions seem wrong.

Keep Wavefront MTL files next to the model or in the folders specified by `mtllib`. The loader searches for texture files relative to the material library and the OBJ.

PLY supports both byte orders, per-vertex normals and colors, and polygon faces. A file with vertices and no faces opens as a point cloud.

## License

RustView and the Flex examples are available under the [MIT license](LICENSE). The viewer uses [ufbx](https://github.com/ufbx/ufbx), [gltf-rs](https://github.com/gltf-rs/gltf), [draco-gltf](https://github.com/Filyus/draco-rust), [egui](https://github.com/emilk/egui) and [Phosphor Icons](https://phosphoricons.com/), among other projects.
