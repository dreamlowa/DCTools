use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=DCTOOLS_BUILD_ID");
    let build_id = env::var("DCTOOLS_BUILD_ID").unwrap_or_default();
    println!("cargo:rustc-env=DCTOOLS_BUILD_ID={build_id}");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = manifest.join("../../../icons/dc-tools-3.ico");
        println!("cargo:rerun-if-changed={}", icon.display());
        let icon_path = icon
            .canonicalize()
            .expect("не найдена иконка icons/dc-tools-3.ico");
        let icon_path = icon_path.to_string_lossy();
        let icon_path = icon_path.strip_prefix(r"\\?\").unwrap_or(&icon_path);
        let package_version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon_path);
        res.set("ProductName", "DC Tools");
        res.set("FileDescription", "DC Tools");
        res.set("OriginalFilename", "DCTools-rust.exe");
        res.set("ProductVersion", &package_version);
        res.set("FileVersion", &package_version);
        res.compile()
            .expect("не удалось встроить иконку и ресурсы Windows");
    }

    let candidates = [
        manifest.join("../../vendor/pdfium/bin/pdfium.dll"),
        manifest.join("../../vendor/pdfium/bin/x64/pdfium.dll"),
    ];
    for path in &candidates {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let generated = out_dir.join("embedded_pdfium.rs");
    let code = if let Some(source) = candidates.into_iter().find(|path| path.is_file()) {
        fs::copy(&source, out_dir.join("embedded_pdfium.dll"))
            .expect("не удалось скопировать pdfium.dll для встраивания");
        "pub const EMBEDDED_PDFIUM: Option<&[u8]> = Some(include_bytes!(concat!(env!(\"OUT_DIR\"), \"/embedded_pdfium.dll\")));\n"
    } else {
        "pub const EMBEDDED_PDFIUM: Option<&[u8]> = None;\n"
    };
    fs::write(&generated, code).expect("не удалось записать embedded_pdfium.rs");
}
