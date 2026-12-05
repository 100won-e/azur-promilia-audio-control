fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/alt_tab_mute.ico");
        res.set("ProductName", "Azur Promilia Audio Control");
        res.set("FileDescription", "Azur Promilia Audio Control");
        res.set("OriginalFilename", "azur_promilia_audio_control.exe");
        res.set("ProductVersion", "1.4.1.0");
        res.set("FileVersion", "1.4.1.0");
        res.compile().expect("아이콘 리소스 생성 실패");
    }
}
