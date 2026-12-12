"""Build the portable Windows viewer. Only explicitly listed files enter the ZIP."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"


def build():
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    flags = [
        "-Ctarget-feature=+crt-static",
        f"--remap-path-prefix={Path.home()}=/user",
        f"--remap-path-prefix={cargo}=/.cargo",
        f"--remap-path-prefix={ROOT}=/rustview",
    ]
    # MSVC assert() embeds an absolute, UTF-16 source path in C objects.
    # Use the release configuration for the bundled C library as well.
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    cflags = "CFLAGS_" + TARGET.replace("-", "_")
    env[cflags] = env.get(cflags, "") + " -DNDEBUG"
    result = subprocess.run(
        ["cargo", "build", "--locked", "--release", "--jobs", "6",
         "--target", TARGET, "--message-format=json-render-diagnostics"],
        env=env,
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    )
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1",
         "--filter-platform", TARGET], cwd=ROOT,
    ))
    linked = set()
    binary = None
    for line in result.stdout.splitlines():
        artifact = json.loads(line)
        if artifact["reason"] != "compiler-artifact":
            continue
        if artifact["target"]["name"] == "rustview" and artifact["executable"]:
            binary = Path(artifact["executable"])
        # Exclude build scripts, host-side proc macros and inactive dependencies.
        if any(TARGET in Path(f).parts and f.endswith(".rlib") for f in artifact["filenames"]):
            linked.add(artifact["package_id"])
    if binary is None or not linked:
        raise RuntimeError("Cargo did not return Windows build artifacts.")
    crates = [pkg for pkg in meta["packages"] if pkg["id"] in linked]
    if len(crates) != len(linked):
        raise RuntimeError("Incomplete dependency metadata.")
    return binary, crates


def notices(crates):
    folders = {p["name"]: Path(p["manifest_path"]).parent for p in crates}
    apache = (folders["anyhow"] / "LICENSE-APACHE").read_text(encoding="utf-8")
    boost = (folders["error-code"] / "LICENSE").read_text(encoding="utf-8")
    mit = (ROOT / "LICENSE").read_text(encoding="utf-8").split("\n\n", 2)[2]
    # Workspace-level license files are missing in a few published crates.
    extra = {
        "ufbx": ("Copyright (c) 2020 Samuli Raivio", "https://github.com/ufbx/ufbx"),
        "Phosphor Icons": ("Copyright (c) 2020-2021 Phosphor Icons", "https://github.com/phosphor-icons/web"),
        "meshoptimizer": ("Copyright (c) 2016-2025 Arseny Kapoulkine", "https://github.com/zeux/meshoptimizer"),
    }
    texts = {}

    def add(label, text):
        texts.setdefault(text.strip(), []).append(label)

    for name, (copyright_line, url) in extra.items():
        add(f"{name} · {url}", f"MIT License\n\n{copyright_line}\n\n{mit}")

    for pkg in crates:
        label = f"{pkg['name']} {pkg['version']} · {pkg['license']}"
        folder = Path(pkg["manifest_path"]).parent
        files = [p for p in folder.iterdir() if p.is_file() and
                 p.name.lower().startswith(("license", "licence", "copyright", "copying", "unlicense", "notice"))]
        if files:
            for path in sorted(files):
                add(f"{label} · {path.name}", path.read_text(encoding="utf-8-sig"))
        elif "Apache-2.0" in pkg["license"]:
            add(label, apache)
        elif pkg["license"] == "BSL-1.0":
            add(label, boost)
        elif pkg["name"] not in extra:
            raise RuntimeError(f"Missing license for {label}")
    for path in sorted((folders["epaint_default_fonts"] / "fonts").glob("*.txt")):
        add(f"egui fonts · {path.name}", path.read_text(encoding="utf-8-sig"))
    blocks = ["RustView · Third-party notices"]
    for text, labels in texts.items():
        blocks.append("\n".join(sorted(labels)) + "\n\n" + text)
    return ("\n\n" + "=" * 76 + "\n\n").join(blocks) + "\n"


def main():
    binary, crates = build()
    licenses = notices(crates)
    data = binary.read_bytes()
    check = data.lower()
    for path in (ROOT, Path.home()):
        for encoding in ("utf-8", "utf-16-le"):
            if str(path).encode(encoding).lower() in check:
                raise RuntimeError("A local build path remains in the executable.")
    dest = ROOT / "RustView.exe"
    if not dest.exists() or dest.read_bytes() != data:
        shutil.copyfile(binary, dest)
    archive = ROOT / "RustView-Windows-x64.zip"
    with ZipFile(archive, "w", compression=ZIP_DEFLATED, compresslevel=9) as package:
        for name in ("RustView.exe", "README.md", "LICENSE", "docs/RustView.png",
                     "tests/fixtures/Flex.fbx", "tests/fixtures/Flex.glb",
                     "tests/fixtures/linked/Display.fbx", "tests/fixtures/linked/Motion bank.fbx",
                     "tests/fixtures/external/Flex.gltf", "tests/fixtures/external/Flex data.bin",
                     "tests/fixtures/static/Flex.obj", "tests/fixtures/static/Flex.mtl",
                     "tests/fixtures/static/Flex.ply", "tests/fixtures/static/Flex.stl"):
            package.write(ROOT / name, name)
        package.writestr("THIRD_PARTY_NOTICES.txt", licenses)
        sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
        rust = sysroot / "share/doc/rust/COPYRIGHT-library.html"
        if rust.is_file():
            package.write(rust, "Rust-stdlib-copyright.html")
    for path in (dest, archive):
        print(f"{path.name}  SHA256 {hashlib.sha256(path.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()
