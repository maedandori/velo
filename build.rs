fn main() {
    println!("cargo:rerun-if-changed=assets/velo.png");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let icon = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("velo.ico");
    let img = image::load_from_memory(include_bytes!("assets/velo.png")).expect("decode icon");
    img.save_with_format(&icon, image::ImageFormat::Ico).expect("write icon");
    winresource::WindowsResource::new().set_icon(icon.to_str().unwrap()).compile().expect("embed Windows icon");
}
