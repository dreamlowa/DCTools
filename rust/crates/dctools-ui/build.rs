fn main() {
    println!("cargo:rerun-if-env-changed=DCTOOLS_BUILD_ID");
    let build_id = std::env::var("DCTOOLS_BUILD_ID").unwrap_or_default();
    println!("cargo:rustc-env=DCTOOLS_BUILD_ID={build_id}");
}
