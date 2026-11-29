fn main() {
 println!("cargo:rerun-if-changed=assets/velo.png");
 if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("windows") {
 let img=image::load_from_memory(include_bytes!("assets/velo.png")).expect("decode icon");
 img.save_with_format("assets/velo.ico",image::ImageFormat::Ico).expect("write icon");
 }
 tauri_build::build();
}
