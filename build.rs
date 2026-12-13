fn main() {
    println!("cargo:rerun-if-changed=assets/periramance.png");

    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources();
    }
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    use std::path::PathBuf;

    let out_dir = match std::env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };

    let png_bytes = match std::fs::read("assets/periramance.png") {
        Ok(bytes) => bytes,
        Err(err) => {
            println!("cargo:warning=Could not read assets/periramance.png: {err}");
            return;
        }
    };

    // Build a standard 256x256 PNG-backed Windows .ico container (supported since Windows Vista).
    let mut ico = Vec::with_capacity(22 + png_bytes.len());
    ico.extend_from_slice(&[
        0, 0, // Reserved
        1, 0, // Type = 1 (ICON)
        1, 0, // Image count = 1
        0, // Width (0 = 256)
        0, // Height (0 = 256)
        0, // Color palette count
        0, // Reserved
        1, 0, // Color planes
        32, 0, // Bits per pixel
    ]);
    ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&png_bytes);

    let ico_path = out_dir.join("periramance.ico");
    if let Err(err) = std::fs::write(&ico_path, &ico) {
        println!("cargo:warning=Could not write Windows icon: {err}");
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon(&ico_path.to_string_lossy());
    res.set("ProductName", "Periramance");
    res.set("FileDescription", "Periramance — IRA System Monitor");
    if let Err(err) = res.compile() {
        println!("cargo:warning=Failed to embed Windows resources: {err}");
    }
}
