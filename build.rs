use std::path::Path;

const ICON_PATH: &str = "assets/alt_tab_mute.ico";
const PRODUCT_NAME: &str = "Azur Promilia Audio Control";
const EXE_NAME: &str = "azur_promilia_audio_control.exe";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON_PATH}");

    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    if !Path::new(ICON_PATH).exists() {
        panic!("아이콘 파일이 없습니다: {ICON_PATH}");
    }

    // Cargo.toml의 version을 그대로 가져온다. 버전은 한 곳에서만 고친다.
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.4.2".into());
    let file_version = format!("{version}.0");

    let mut res = winres::WindowsResource::new();
    res.set_icon(ICON_PATH);
    res.set("ProductName", PRODUCT_NAME);
    res.set("FileDescription", PRODUCT_NAME);
    res.set("OriginalFilename", EXE_NAME);
    res.set("ProductVersion", &file_version);
    res.set("FileVersion", &file_version);
    res.compile().expect("아이콘 리소스 생성 실패");
}