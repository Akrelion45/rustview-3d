#[cfg(windows)]
#[path = "src/logo.rs"]
mod logo;

fn main() {
    println!("cargo:rerun-if-changed=src/logo.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    #[cfg(windows)]
    {
        let path =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("RustView.ico");
        let sizes = [16usize, 24, 32, 48, 64, 128, 256];
        let mut bytes = vec![0, 0, 1, 0, sizes.len() as u8, 0];
        let mut offset = 6 + sizes.len() * 16;
        for size in sizes {
            let len = 40 + size * size * 4 + size.div_ceil(32) * 4 * size;
            bytes.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
            bytes.extend((len as u32).to_le_bytes());
            bytes.extend((offset as u32).to_le_bytes());
            offset += len;
        }
        for size in sizes {
            for n in [
                40u32,
                size as u32,
                (size * 2) as u32,
                1 + (32 << 16),
                0,
                (size * size * 4) as u32,
                0,
                0,
                0,
                0,
            ] {
                bytes.extend(n.to_le_bytes());
            }
            let rgba = logo::rgba(size, true);
            for row in rgba.chunks_exact(size * 4).rev() {
                for p in row.chunks_exact(4) {
                    bytes.extend([p[2], p[1], p[0], p[3]]);
                }
            }
            bytes.resize(bytes.len() + size.div_ceil(32) * 4 * size, 0);
        }
        std::fs::write(&path, bytes).unwrap();
        winresource::WindowsResource::new()
            .set_icon(path.to_str().unwrap())
            .set("FileDescription", "RustView – 3D viewer")
            .set("ProductName", "RustView")
            .set("OriginalFilename", "RustView.exe")
            .compile()
            .unwrap();
    }
}
