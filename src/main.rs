#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontId, LayerId, Mesh,
    Painter, Pos2, Rect, RichText, Sense, Shape, TextureHandle, TextureOptions, Vec2,
};
use sysinfo::System;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
use winreg::RegKey;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow,
    SW_HIDE, SW_SHOW,
};

// ===== 설정 =====
const GAME_EXE: &str = "AzurPromilia.exe";
const WINDOW_TITLE: &str = "Azur Promilia Audio Control";
const POLL_MS: u64 = 200;
const SCAN_SECS: u64 = 3;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "AzurPromiliaAudioControl";

// ===== 디자인 =====
const TEXT: Color32 = Color32::from_rgb(255, 255, 255);
const SUB: Color32 = Color32::from_rgb(0xd0, 0xdc, 0xec);
const ACCENT: Color32 = Color32::from_rgb(0x9f, 0xd8, 0xff);
const SHADOW: Color32 = Color32::from_black_alpha(200);
const SHADOW_OFFSET: Vec2 = Vec2 { x: 1.0, y: 2.0 };
const PANEL: Color32 = Color32::from_black_alpha(110);

// ===== 밤하늘 테마 =====
type Rgb = [f32; 3];

// TC만 바꾸면 하늘 전체 색조가 바뀌어요.
const TC: Rgb = [142.0, 170.0, 200.0];
const DEEP: Rgb = [7.0, 10.0, 30.0];
const HAZE: Rgb = [30.0, 36.0, 88.0];
const DUST: Rgb = [72.0, 60.0, 130.0];
const WHITE: Rgb = [255.0, 255.0, 255.0];

// ===== 구름 (랜덤 생성) =====
struct Cloud {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    k: f32,
    col: Rgb,
}

fn make_clouds(seed: u64) -> Vec<Cloud> {
    (0..5u64)
        .map(|i| {
            let s = seed.wrapping_add(i * 64 + 7);
            Cloud {
                x: rand01(s) * 100.0,
                y: rand01(s + 1) * 100.0,
                rx: 25.0 + rand01(s + 2) * 30.0,
                ry: 15.0 + rand01(s + 3) * 20.0,
                k: 0.10 + rand01(s + 4) * 0.16,
                col: if rand01(s + 5) < 0.5 { DUST } else { TC },
            }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
struct Settings {
    mute: bool,
    volume: u32,
}
#[derive(Clone, Copy)]
struct OriginalAudio {
    volume: f32,
    mute: bool,
}

type MonitorHandle = Arc<Mutex<Option<JoinHandle<()>>>>;

// ===== 색 계산 =====
fn lerp3(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn mix_tc(pct: f32, other: Rgb) -> Rgb {
    lerp3(other, TC, pct)
}

fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((a.clamp(0.0, 1.0) * 255.0).round() as u8)
}


// ===== 배경 이미지 (한 번 계산해서 캐시) =====
fn build_sky(pw: usize, ph: usize, clouds: &[Cloud]) -> ColorImage {
    let mut buf = vec![0u8; pw * ph * 4];
    let glow = mix_tc(0.5, WHITE);

    for y in 0..ph {
        for x in 0..pw {
            let u = (x as f32 + 0.5) / pw as f32;
            let v = (y as f32 + 0.5) / ph as f32;

            // 위는 깊은 밤, 아래는 청보라
            let mut c = lerp3(DEEP, HAZE, v.powf(1.3));

            // 구름 덩어리
            for cl in clouds.iter() {
                let dx = (u * 100.0 - cl.x) / cl.rx;
                let dy = (v * 100.0 - cl.y) / cl.ry;
                let k = (1.0 - (dx * dx + dy * dy)).clamp(0.0, 1.0).powf(1.5) * cl.k;
                c = lerp3(c, cl.col, k);
            }

            // 왼쪽 아래 지평선 빛
            let gx = (u - 0.12) / 0.9;
            let gy = (v - 1.1) / 0.45;
            let g = (1.0 - (gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0);
            c = lerp3(c, glow, g * g * 0.35);

            // 가장자리 어둡게
            let vx = (u - 0.5) / 0.75;
            let vy = (v - 0.45) / 0.75;
            let d = (vx * vx + vy * vy).sqrt();
            let shade = ((d - 0.6) / 0.6).clamp(0.0, 1.0) * 0.45;
            c = lerp3(c, DEEP, shade);

            let i = (y * pw + x) * 4;
            buf[i] = c[0].round().clamp(0.0, 255.0) as u8;
            buf[i + 1] = c[1].round().clamp(0.0, 255.0) as u8;
            buf[i + 2] = c[2].round().clamp(0.0, 255.0) as u8;
            buf[i + 3] = 255;
        }
    }

    ColorImage::from_rgba_unmultiplied([pw, ph], &buf)
}

// ===== 별 =====
#[derive(Clone, Copy)]
struct Star {
    x: f32,
    y: f32,
    r: f32,
    a: f32,
    phase: f32,
}

// 실행할 때마다 다른 시드를 만들어요.
fn new_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(42)
}

fn make_stars(seed: u64) -> Vec<Star> {
    (0..120u64)
        .map(|i| {
            let s = seed.wrapping_add(i * 16);
            Star {
                x: rand01(s) * 100.0,
                y: rand01(s + 1) * 100.0,
                r: 0.5 + rand01(s + 2).powi(3) * 1.4,
                a: 0.3 + rand01(s + 3) * 0.7,
                phase: rand01(s + 4) * std::f32::consts::TAU,
            }
        })
        .collect()
}

fn draw_stars(painter: &Painter, stars: &[Star], origin: Pos2, size: Vec2, time: f64) {
    let t = time as f32;
    for s in stars {
        let pos = origin + Vec2::new(s.x / 100.0 * size.x, s.y / 100.0 * size.y);
        let twinkle = 0.75 + 0.25 * (t * 1.3 + s.phase).sin();
        let a = s.a * twinkle;
        painter.circle_filled(pos, s.r * 3.0, white(a * 0.06));
        painter.circle_filled(pos, s.r, white(a));
    }
}

// 시드 기반 난수 (0.0 ~ 1.0 미만)
fn rand01(seed: u64) -> f32 {
    let mut x = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

// ===== 별똥별 (예전 버전) =====
struct Meteor {
    period: f32, // 주기(초)
    delay: f32,  // 첫 시작 지연(초)
}

const METEORS: [Meteor; 3] = [
    Meteor { period: 7.0, delay: 6.9 },
    Meteor { period: 9.0, delay: 9.7 },
    Meteor { period: 8.0, delay: 12.1 },
];
const METEOR_TOP: (f32, f32) = (4.0, 45.0);      // 시작 세로 위치 범위 (%)
const METEOR_LEFT: (f32, f32) = (0.0, 65.0);     // 시작 가로 위치 범위 (%)
const METEOR_LEN: (f32, f32) = (56.0, 84.0);     // 선 길이 범위 (px)
const METEOR_ANGLE_RAD: f32 = 0.558_505_4;       // 32도
const METEOR_H: f32 = 1.6;                       // 선 두께 (px)
const METEOR_HEAD_R: f32 = 2.4;                  // 머리 점 반지름
const METEOR_FROM: (f32, f32) = (-96.0, -57.6);  // 0% 위치 (px)
const METEOR_TO: (f32, f32) = (64.0, 40.0);      // 22% 위치 (px)
const METEOR_FADE_IN: f32 = 0.06;                // 투명도 1이 되는 시점
const METEOR_END: f32 = 0.22;                    // 사라지는 시점

// CSS의 ease-in: cubic-bezier(0.42, 0, 1, 1)
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let bz = |p1: f32, p2: f32, s: f32| {
        3.0 * (1.0 - s).powi(2) * s * p1 + 3.0 * (1.0 - s) * s * s * p2 + s * s * s
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if bz(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bz(y1, y2, (lo + hi) * 0.5)
}

fn ease_in(t: f32) -> f32 {
    cubic_bezier(0.42, 0.0, 1.0, 1.0, t.clamp(0.0, 1.0))
}

fn lerp_range(range: (f32, f32), t: f32) -> f32 {
    range.0 + (range.1 - range.0) * t
}

struct Shot {
    head: Pos2,
    len: f32,
    alpha: f32,
}

// 한 별똥별의 현재 상태를 계산해요. 보이지 않는 시간이면 None을 돌려줘요.
fn meteor_shot(i: usize, m: &Meteor, time: f64, origin: Pos2, size: Vec2) -> Option<Shot> {
    let since = time - m.delay as f64;
    if since < 0.0 {
        return None;
    }

    let period = m.period as f64;
    let cycle = (since / period).floor();
    let phase = ((since - cycle * period) / period) as f32;
    if phase >= METEOR_END {
        return None;
    }

    // 주기가 바뀔 때마다 위치와 길이를 랜덤으로 정해요.
    let seed = i as u64 * 1_000_003 + cycle as u64;
    let top = lerp_range(METEOR_TOP, rand01(seed * 3));
    let left = lerp_range(METEOR_LEFT, rand01(seed * 3 + 1));
    let len = lerp_range(METEOR_LEN, rand01(seed * 3 + 2));

    // 위치: 0%에서 22%까지 ease-in으로 이동해요.
    let k = ease_in(phase / METEOR_END);
    let dx = METEOR_FROM.0 + (METEOR_TO.0 - METEOR_FROM.0) * k;
    let dy = METEOR_FROM.1 + (METEOR_TO.1 - METEOR_FROM.1) * k;

    // 투명도: 0 → 6%에서 1 → 22%에서 0
    let alpha = if phase < METEOR_FADE_IN {
        ease_in(phase / METEOR_FADE_IN)
    } else {
        1.0 - ease_in((phase - METEOR_FADE_IN) / (METEOR_END - METEOR_FADE_IN))
    };

    let base = origin
        + Vec2::new(
            left / 100.0 * size.x + len,
            top / 100.0 * size.y + METEOR_H / 2.0,
        );

    Some(Shot {
        head: base + Vec2::new(dx, dy),
        len,
        alpha,
    })
}

fn push_quad(mesh: &mut Mesh, p: [Pos2; 4], c: [Color32; 4]) {
    let i = mesh.vertices.len() as u32;
    for k in 0..4 {
        mesh.colored_vertex(p[k], c[k]);
    }
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

// 꼬리 → 머리 방향으로 투명 → 흰색(35%) → 흰색 그라데이션 띠를 그려요.
fn streak(mesh: &mut Mesh, tail: Pos2, head: Pos2, perp: Vec2, half_w: f32, a: f32) {
    let at = |f: f32| tail + (head - tail) * f;
    let n = perp * half_w;
    let f1 = 0.35;

    push_quad(
        mesh,
        [at(0.0) + n, at(0.0) - n, at(f1) - n, at(f1) + n],
        [white(0.0), white(0.0), white(a), white(a)],
    );
    push_quad(
        mesh,
        [at(f1) + n, at(f1) - n, at(1.0) - n, at(1.0) + n],
        [white(a); 4],
    );
}

fn draw_meteors(painter: &Painter, origin: Pos2, size: Vec2, time: f64) {
    let dir = Vec2::new(METEOR_ANGLE_RAD.cos(), METEOR_ANGLE_RAD.sin());
    let perp = Vec2::new(-dir.y, dir.x);

    for (i, m) in METEORS.iter().enumerate() {
        let Some(shot) = meteor_shot(i, m, time, origin, size) else {
            continue;
        };
        let head = shot.head;
        let tail = head - dir * shot.len;
        let a = shot.alpha;

        // 빛 번짐 + 선
        let mut mesh = Mesh::default();
        streak(&mut mesh, tail, head, perp, 3.5, a * 0.18);
        streak(&mut mesh, tail, head, perp, METEOR_H / 2.0, a);
        painter.add(Shape::mesh(mesh));

        // 머리 점 + 약한 빛
        painter.circle_filled(head, 6.0, white(a * 0.10));
        painter.circle_filled(head, 3.6, white(a * 0.25));
        painter.circle_filled(head, METEOR_HEAD_R, white(a));
    }
}

// ===== 폰트 =====
// 영문과 숫자 폰트는 exe에 포함해요. 한글은 맑은 고딕을 Windows에서 불러와요.
const MAIN_FONT_BYTES: &[u8] = include_bytes!("../assets/font_main.ttf");
const TITLE_FONT_BYTES: &[u8] = include_bytes!("../assets/font_title.ttf");
const KOREAN_FONT: &str = "C:\\Windows\\Fonts\\malgun.ttf";
const KOREAN_BOLD_FONT: &str = "C:\\Windows\\Fonts\\malgunbd.ttf";

fn title_font() -> FontFamily {
    FontFamily::Name("Title".into())
}

fn load_font(fonts: &mut FontDefinitions, name: &str, path: &str) -> bool {
    match std::fs::read(path) {
        Ok(data) => {
            fonts
                .font_data
                .insert(name.to_owned(), FontData::from_owned(data));
            true
        }
        Err(_) => false,
    }
}

fn setup_fonts(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());

    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("main".to_owned(), FontData::from_static(MAIN_FONT_BYTES));
    fonts
        .font_data
        .insert("title".to_owned(), FontData::from_static(TITLE_FONT_BYTES));

    let has_korean = load_font(&mut fonts, "korean", KOREAN_FONT);
    let has_korean_bold = load_font(&mut fonts, "korean_bold", KOREAN_BOLD_FONT);

    // 본문: 영문 폰트, 없는 글자는 한글 폰트에서 가져와요.
    let body = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_korean {
        body.insert(0, "korean".to_owned());
    }
    body.insert(0, "main".to_owned());

    // 제목: 굵은 영문 폰트, 그다음 굵은 한글 폰트예요.
    let mut title_list = vec!["title".to_owned()];
    if has_korean_bold {
        title_list.push("korean_bold".to_owned());
    } else if has_korean {
        title_list.push("korean".to_owned());
    }
    fonts.families.insert(title_font(), title_list);

    ctx.set_fonts(fonts);
}

// 그림자를 깔고 글자를 그려요.
fn shadow_text(ui: &mut egui::Ui, text: &str, font: FontId, color: Color32) {
    let painter = ui.painter().clone();
    let main = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    let shadow = painter.layout_no_wrap(text.to_owned(), font, SHADOW);

    let size = main.size() + SHADOW_OFFSET;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    painter.galley(rect.min + SHADOW_OFFSET, shadow, SHADOW);
    painter.galley(rect.min, main, color);
}

// ===== 원래 오디오 상태 저장 (비정상 종료 대비) =====
fn recovery_path() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("audio_recovery.txt")))
        .unwrap_or_else(|| std::path::PathBuf::from("audio_recovery.txt"))
}

fn save_recovery(o: OriginalAudio) {
    let _ = std::fs::write(recovery_path(), format!("{} {}", o.volume, o.mute as u8));
}

fn load_recovery() -> Option<OriginalAudio> {
    let text = std::fs::read_to_string(recovery_path()).ok()?;
    let mut parts = text.split_whitespace();
    let volume: f32 = parts.next()?.parse().ok()?;
    let mute = parts.next()? == "1";
    Some(OriginalAudio { volume, mute })
}

fn clear_recovery() {
    let _ = std::fs::remove_file(recovery_path());
}
fn foreground_pid() -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid as *mut u32));
        pid
    }
}
fn apply(
    pids: &HashSet<u32>,
    active: bool,
    s: Settings,
    originals: &mut HashMap<u32, OriginalAudio>,
) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;

        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;

        for i in 0..sessions.GetCount()? {
            let control = sessions.GetSession(i)?;
            let control2: IAudioSessionControl2 = control.cast()?;
            let pid = control2.GetProcessId()?;

            if !pids.contains(&pid) {
                continue;
            }

            let volume: ISimpleAudioVolume = control.cast()?;

            // 저장된 파일이 있으면 그 값을 원래 값으로 써요.
            // 없으면 지금 값을 읽어서 파일에 저장해요.
            let original = *originals.entry(pid).or_insert_with(|| {
                if let Some(saved) = load_recovery() {
                    return saved;
                }
                let volume_value = volume.GetMasterVolume().unwrap_or_else(|e| {
                    log_error(&format!("볼륨 읽기 실패, 기본값 1.0 사용: {e:?}"));
                    1.0
                });
                let mute_value = volume
                    .GetMute()
                    .map(|v| v.as_bool())
                    .unwrap_or_else(|e| {
                        log_error(&format!("음소거 상태 읽기 실패, 해제 상태로 가정: {e:?}"));
                        false
                    });
                let o = OriginalAudio {
                    volume: volume_value,
                    mute: mute_value,
                };
                save_recovery(o);
                o
            });

            if active {
                // 게임 창 활성화: 원래 상태 복구
                volume.SetMasterVolume(original.volume, std::ptr::null())?;
                volume.SetMute(original.mute, std::ptr::null())?;
            } else if s.mute {
                // 비활성화: 음소거
                volume.SetMute(true, std::ptr::null())?;
            } else {
                // 비활성화: 지정한 볼륨 적용
                volume.SetMute(false, std::ptr::null())?;
                volume.SetMasterVolume(
                    s.volume as f32 / 100.0,
                    std::ptr::null(),
                )?;
            }
        }
    }

    Ok(())
}
struct ComGuard;

impl ComGuard {
    fn new() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()?; }
        Ok(Self)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize(); }
    }
}
fn monitor(settings: Arc<Mutex<Settings>>, stop: Arc<AtomicBool>) {
    let _com = match ComGuard::new() {
        Ok(com) => com,
        Err(error) => {
            log_error(&format!("COM 초기화 실패: {error}"));
            return;
        }
    };

    let mut sys = System::new();
    let mut pids: HashSet<u32> = HashSet::new();
    let mut originals: HashMap<u32, OriginalAudio> = HashMap::new();

    let mut last_scan =
        Instant::now() - Duration::from_secs(SCAN_SECS + 1);

    let mut last_key: Option<(bool, Settings)> = None;

    while !stop.load(Ordering::Relaxed) {
        if last_scan.elapsed() > Duration::from_secs(SCAN_SECS) {
            sys.refresh_processes();

            pids = sys
                .processes()
                .iter()
                .filter(|(_, p)| p.name().eq_ignore_ascii_case(GAME_EXE))
                .map(|(pid, _)| pid.as_u32())
                .collect();

            // 게임이 꺼져 있으면 복구 파일도 지운다.
            if pids.is_empty() {
                clear_recovery();
            }

            // 꺼진 프로세스의 저장값은 버린다.
            originals.retain(|pid, _| pids.contains(pid));

            last_scan = Instant::now();
            last_key = None;
        }

        if !pids.is_empty() {
            let active = pids.contains(&foreground_pid());
            let s = *settings.lock().unwrap();
            let key = (active, s);

            if last_key != Some(key) {
                match apply(&pids, active, s, &mut originals) {
                    Ok(()) => last_key = Some(key),
                    Err(error) => log_error(&format!("오디오 적용 실패: {error:?}")),
                }
            }
        }

        thread::sleep(Duration::from_millis(POLL_MS));
    }

    // 종료할 때 원래 볼륨으로 되돌리고 복구 파일을 지운다.
    if !pids.is_empty() {
        if let Err(error) = apply(
            &pids,
            true,
            *settings.lock().unwrap(),
            &mut originals,
        ) {
            log_error(&format!("종료 시 복구 실패: {error:?}"));
        }
        clear_recovery();
    }
}

// ===== 시작프로그램 =====
fn is_startup_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS)
        .and_then(|key| key.get_value::<String, _>(RUN_NAME))
        .is_ok()
}

fn set_startup(enabled: bool) -> std::io::Result<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS)?;
    if enabled {
        let exe = std::env::current_exe()?;
        key.set_value(RUN_NAME, &format!("\"{}\" --autostart", exe.display()))?;
    } else {
        let _ = key.delete_value(RUN_NAME);
    }
    Ok(())
}
// ===== 단일 실행 =====
const MUTEX_NAME: &str = "Local\\AzurPromiliaAudioControl";

fn claim_single_instance() -> Option<HANDLE> {
    let name: Vec<u16> = MUTEX_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(handle)
    }
}
// ===== 창 표시/숨김 =====
// 숨겨진 창은 eframe 명령이 먹지 않아서 Windows API로 직접 다뤄요.
fn find_settings_window() -> Option<HWND> {
    let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())).ok() }
}

fn show_settings_window() {
    if let Some(hwnd) = find_settings_window() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn hide_settings_window() {
    if let Some(hwnd) = find_settings_window() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn quit(stop: &AtomicBool, monitor: &MonitorHandle) {
    stop.store(true, Ordering::Relaxed);
    if let Some(handle) = monitor.lock().unwrap().take() {
        let _ = handle.join();
    }
    std::process::exit(0);
}

// ===== 로그 =====
fn log_path() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("alt_tab_mute_error.log")))
        .unwrap_or_else(|| std::path::PathBuf::from("alt_tab_mute_error.log"))
}
// 에러를 로그 파일에 남긴다.
fn log_error(message: &impl std::fmt::Display) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(file, "{message}");
    }
}

fn install_panic_log() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
        {
            let _ = writeln!(f, "{info}");
        }
    }));
}

fn load_rgba(bytes: &[u8]) -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(bytes)
        .expect("아이콘 로드 실패")
        .to_rgba8();
    let (w, h) = img.dimensions();
    (img.into_raw(), w, h)
}

// ===== 앱 =====
struct SkyCache {
    size: (usize, usize),
    tex: TextureHandle,
}

struct App {
    settings: Arc<Mutex<Settings>>,
    mute_item: CheckMenuItem,
    _tray: TrayIcon,
    startup: bool,
    sky: Option<SkyCache>,
    stars: Vec<Star>,
    clouds: Vec<Cloud>,
	autostart: bool,
    initialized: bool,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
		if !self.initialized {
            self.initialized = true;
            if self.autostart {
                hide_settings_window();
            }
        }
        // X 버튼은 종료 대신 트레이로 숨겨요.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            hide_settings_window();
        }
        // 창이 숨겨져 있으면 애니메이션을 멈춰서 CPU를 아껴요.
        let visible = ctx.input(|i| i.viewport().minimized != Some(true))
            && find_settings_window()
                .map(|hwnd| unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool() })
                .unwrap_or(false);
        if !visible {
            ctx.request_repaint_after(Duration::from_millis(500));
            return;
        }
        // 배경은 창 크기가 바뀔 때만 다시 계산해요.
        let screen = ctx.screen_rect();
        let ppp = ctx.pixels_per_point();
        let pw = (screen.width() * ppp).round().max(1.0) as usize;
        let ph = (screen.height() * ppp).round().max(1.0) as usize;
        if self.sky.as_ref().map_or(true, |c| c.size != (pw, ph)) {
            let tex = ctx.load_texture(
                "night_sky",
                build_sky(pw, ph, &self.clouds),
                TextureOptions::LINEAR,
            );
            self.sky = Some(SkyCache { size: (pw, ph), tex });
        }

        let painter = ctx.layer_painter(LayerId::background());
        if let Some(sky) = &self.sky {
            painter.image(
                sky.tex.id(),
                screen,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let time = ctx.input(|i| i.time);
        draw_stars(&painter, &self.stars, screen.min, screen.size(), time);
        painter.rect_filled(screen.shrink(8.0), 14.0, PANEL);
        draw_meteors(&painter, screen.min, screen.size(), time);
        ctx.request_repaint_after(Duration::from_millis(33));

        let mut s = *self.settings.lock().unwrap();
        let mut mute_changed = false;
        let mut startup = self.startup;
        let mut startup_changed = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::same(20.0)))
            .show(ctx, |ui| {
                shadow_text(ui, "게임 소리 조절", FontId::new(18.0, title_font()), TEXT);
                shadow_text(ui, "AzurPromilia", FontId::new(12.0, FontFamily::Proportional), SUB);
                ui.add_space(14.0);

                shadow_text(ui, "창 비활성 시 볼륨", FontId::new(12.0, FontFamily::Proportional), SUB);
                let (text, color) = if s.mute {
                    ("음소거".to_string(), SUB)
                } else {
                    (format!("{}%", s.volume), ACCENT)
                };
                shadow_text(ui, &text, FontId::new(30.0, title_font()), color);
                ui.add_space(6.0);

                let slider = egui::Slider::new(&mut s.volume, 0..=100).show_value(false);
                if ui.add_enabled(!s.mute, slider).changed() {
                    mute_changed = true;
                }

                ui.add_space(14.0);
                let mute_label = RichText::new("창 비활성 시 음소거").size(13.0).strong().color(TEXT);
                if ui.checkbox(&mut s.mute, mute_label).changed() {
                    mute_changed = true;
                }

                let hint = if s.mute {
                    "창이 비활성화되면 게임 소리를 끕니다"
                } else {
                    "창이 비활성화되면 슬라이더 값만큼 줄입니다"
                };
                ui.add_space(6.0);
                shadow_text(ui, hint, FontId::new(11.0, FontFamily::Proportional), SUB);

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(4.0);
                let startup_label = RichText::new("Windows 시작 시 자동 실행").size(13.0).strong().color(TEXT);
                if ui.checkbox(&mut startup, startup_label).changed() {
                    startup_changed = true;
                }

                ui.add_space(8.0);
                shadow_text(
                    ui,
                    concat!("v", env!("CARGO_PKG_VERSION")),
                    FontId::new(10.0, FontFamily::Proportional),
                    SUB,
                );
            });
        if mute_changed {
            *self.settings.lock().unwrap() = s;
            self.mute_item.set_checked(s.mute);
        }

        if startup_changed {
            if set_startup(startup).is_ok() {
                self.startup = startup;
            } else {
                // 등록에 실패하면 체크박스를 실제 상태로 되돌려요.
                self.startup = is_startup_enabled();
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    install_panic_log();

    let Some(_instance) = claim_single_instance() else {
        return Ok(());
    };

    let autostart = std::env::args().any(|a| a == "--autostart");

    let settings = Arc::new(Mutex::new(Settings { mute: true, volume: 10 }));
    let stop = Arc::new(AtomicBool::new(false));
    let monitor_handle: MonitorHandle = Arc::new(Mutex::new(None));

    {
        let (s, st) = (settings.clone(), stop.clone());
        *monitor_handle.lock().unwrap() = Some(thread::spawn(move || monitor(s, st)));
    }

    // 트레이 아이콘과 창 아이콘에 같은 이미지를 써요.
    let (rgba, w, h) = load_rgba(include_bytes!("../assets/alt_tab_mute.png"));
    let tray_img = tray_icon::Icon::from_rgba(rgba.clone(), w, h).expect("아이콘 변환 실패");
    let window_icon = egui::IconData { rgba, width: w, height: h };

    let open = MenuItem::new("설정창 열기", true, None);
    let mute_item = CheckMenuItem::new("창 비활성 시 음소거", true, true, None);
    let quit_item = MenuItem::new("종료", true, None);
    let menu = Menu::new();
    menu.append(&open).unwrap();
    menu.append(&mute_item).unwrap();
    menu.append(&PredefinedMenuItem::separator()).unwrap();
    menu.append(&quit_item).unwrap();

    let open_id = open.id().clone();
    let mute_id = mute_item.id().clone();
    let quit_id = quit_item.id().clone();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([340.0, 300.0])
            .with_resizable(false)
            .with_visible(false)
            .with_title(WINDOW_TITLE)
            .with_icon(window_icon),
        ..Default::default()
    };

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);

            // 트레이 이벤트는 창 상태와 상관없이 콜백에서 바로 처리해요.
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,	
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show_settings_window();
                }
            }));

            let settings_menu = settings.clone();
            let stop_menu = stop.clone();
            let monitor_menu = monitor_handle.clone();
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                if event.id == open_id {
                    show_settings_window();
                } else if event.id == mute_id {
                    // 체크 상태는 메뉴가 스스로 바꾸므로 설정값만 뒤집어요.
                    let mut s = settings_menu.lock().unwrap();
                    s.mute = !s.mute;
                } else if event.id == quit_id {
                    quit(&stop_menu, &monitor_menu);
                }
            }));

            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip(WINDOW_TITLE)
                .with_icon(tray_img)
                .build()
                .expect("트레이 생성 실패");

            let seed = new_seed();
            Ok(Box::new(App {
                settings,
                mute_item,
                _tray: tray,
                startup: is_startup_enabled(),
                sky: None,
                stars: make_stars(seed),
                clouds: make_clouds(seed),
				autostart,
                initialized: false,
            }))
        }),
    )
}
