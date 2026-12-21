#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashSet;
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
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, ShowWindow, SW_HIDE, SW_SHOWNA,
};

const GAME_EXE: &str = "AzurPromilia.exe";
const WINDOW_TITLE: &str = "Azur Promilia Audio Control";
const POLL_MS: u64 = 200;
const SCAN_SECS: u64 = 3;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "AzurPromiliaAudioControl";
const MUTEX_NAME: &str = "Local\\AzurPromiliaAudioControl";
const ANIM_FRAME_MS: u64 = 66;

// 글자 색. 어두운 밤하늘 위에서 읽히도록 밝게 잡았다.
const TEXT: Color32 = Color32::from_rgb(0xf4, 0xf8, 0xff);
const SUB: Color32 = Color32::from_rgb(0xe6, 0xee, 0xf8);
const ACCENT: Color32 = Color32::from_rgb(0x9f, 0xd8, 0xff);
const SHADOW: Color32 = Color32::from_black_alpha(200);
const SHADOW_OFFSET: Vec2 = Vec2 { x: 1.0, y: 2.0 };
const PANEL: Color32 = Color32::from_black_alpha(110);

// 하늘 색. TC를 바꾸면 전체 색조가 같이 바뀐다.
type Rgb = [f32; 3];

const TC: Rgb = [142.0, 170.0, 200.0];
const DEEP: Rgb = [10.0, 14.0, 38.0];
const HAZE: Rgb = [38.0, 46.0, 102.0];
const DUST: Rgb = [72.0, 60.0, 130.0];
const WHITE: Rgb = [255.0, 255.0, 255.0];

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

// 설정값.
// mute: 비활성 시 음소거할지 여부
// inactive_volume: 비활성 시 볼륨(0~100). mute가 false일 때만 쓴다.
// restore_volume: 활성 시 복원할 볼륨(0~100).
#[derive(Clone, Copy, PartialEq)]
struct Settings {
    mute: bool,
    inactive_volume: u32,
    restore_volume: u32,
    animation: bool,
}

type MonitorHandle = Arc<Mutex<Option<JoinHandle<()>>>>;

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

// 창 크기가 바뀔 때만 다시 만든다.
fn build_sky(pw: usize, ph: usize, clouds: &[Cloud]) -> ColorImage {
    let mut buf = vec![0u8; pw * ph * 4];
    let glow = mix_tc(0.5, WHITE);

    for y in 0..ph {
        for x in 0..pw {
            let u = (x as f32 + 0.5) / pw as f32;
            let v = (y as f32 + 0.5) / ph as f32;

            let mut c = lerp3(DEEP, HAZE, v.powf(1.3));

            for cl in clouds.iter() {
                let dx = (u * 100.0 - cl.x) / cl.rx;
                let dy = (v * 100.0 - cl.y) / cl.ry;
                let k = (1.0 - (dx * dx + dy * dy)).clamp(0.0, 1.0).powf(1.5) * cl.k;
                c = lerp3(c, cl.col, k);
            }

            let gx = (u - 0.12) / 0.9;
            let gy = (v - 1.1) / 0.45;
            let g = (1.0 - (gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0);
            c = lerp3(c, glow, g * g * 0.35);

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

#[derive(Clone, Copy)]
struct Star {
    x: f32,
    y: f32,
    r: f32,
    a: f32,
    phase: f32,
}

// 실행할 때마다 다른 시드를 쓴다.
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

// 시드 기반 난수, 0.0 이상 1.0 미만
fn rand01(seed: u64) -> f32 {
    let mut x = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

struct Meteor {
    period: f32,
    delay: f32,
}

const METEORS: [Meteor; 3] = [
    Meteor { period: 7.0, delay: 6.9 },
    Meteor { period: 9.0, delay: 9.7 },
    Meteor { period: 8.0, delay: 12.1 },
];
const METEOR_TOP: (f32, f32) = (4.0, 45.0);
const METEOR_LEFT: (f32, f32) = (0.0, 65.0);
const METEOR_LEN: (f32, f32) = (56.0, 84.0);
const METEOR_ANGLE_RAD: f32 = 0.558_505_4; // 32도
const METEOR_H: f32 = 1.6;
const METEOR_HEAD_R: f32 = 2.4;
const METEOR_FROM: (f32, f32) = (-96.0, -57.6);
const METEOR_TO: (f32, f32) = (64.0, 40.0);
const METEOR_FADE_IN: f32 = 0.06;
const METEOR_END: f32 = 0.22;

// CSS ease-in과 같은 곡선: cubic-bezier(0.42, 0, 1, 1)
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

// 시작 전이거나 끝났으면 None.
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

    // 주기가 바뀔 때마다 위치와 길이를 새로 뽑는다.
    let seed = i as u64 * 1_000_003 + cycle as u64;
    let top = lerp_range(METEOR_TOP, rand01(seed * 3));
    let left = lerp_range(METEOR_LEFT, rand01(seed * 3 + 1));
    let len = lerp_range(METEOR_LEN, rand01(seed * 3 + 2));

    let k = ease_in(phase / METEOR_END);
    let dx = METEOR_FROM.0 + (METEOR_TO.0 - METEOR_FROM.0) * k;
    let dy = METEOR_FROM.1 + (METEOR_TO.1 - METEOR_FROM.1) * k;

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

// 꼬리 쪽은 투명, 머리 쪽은 흰색인 띠.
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

        let mut mesh = Mesh::default();
        streak(&mut mesh, tail, head, perp, 3.5, a * 0.18);
        streak(&mut mesh, tail, head, perp, METEOR_H / 2.0, a);
        painter.add(Shape::mesh(mesh));

        painter.circle_filled(head, 6.0, white(a * 0.10));
        painter.circle_filled(head, 3.6, white(a * 0.25));
        painter.circle_filled(head, METEOR_HEAD_R, white(a));
    }
}

// 영문과 숫자는 exe에 포함하고, 한글은 시스템 맑은 고딕을 읽는다.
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

// 설정창 위젯(체크박스, 슬라이더)의 글자와 선을 어두운 배경에서 읽히게 맞춘다.
fn setup_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();

    visuals.override_text_color = Some(TEXT);
    visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    visuals.widgets.inactive.fg_stroke.color = TEXT;
    visuals.widgets.hovered.fg_stroke.color = Color32::WHITE;
    visuals.widgets.active.fg_stroke.color = Color32::WHITE;

    // 슬라이더 트랙과 손잡이. 트랙은 배경보다 밝게, 채워진 부분은 강조색으로.
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x3a, 0x44, 0x66);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x3a, 0x44, 0x66);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x4a, 0x56, 0x80);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.selection.bg_fill = ACCENT;

    ctx.set_visuals(visuals);
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("main".to_owned(), FontData::from_static(MAIN_FONT_BYTES));
    fonts
        .font_data
        .insert("title".to_owned(), FontData::from_static(TITLE_FONT_BYTES));

    let has_korean = load_font(&mut fonts, "korean", KOREAN_FONT);
    let has_korean_bold = load_font(&mut fonts, "korean_bold", KOREAN_BOLD_FONT);

    // 빠진 글자는 뒤에 있는 한글 폰트에서 찾는다.
    let body = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_korean {
        body.insert(0, "korean".to_owned());
    }
    body.insert(0, "main".to_owned());

    let mut title_list = vec!["title".to_owned()];
    if has_korean_bold {
        title_list.push("korean_bold".to_owned());
    } else if has_korean {
        title_list.push("korean".to_owned());
    }
    fonts.families.insert(title_font(), title_list);

    ctx.set_fonts(fonts);
}

fn shadow_text(ui: &mut egui::Ui, text: &str, font: FontId, color: Color32) {
    let painter = ui.painter().clone();
    let main = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    let shadow = painter.layout_no_wrap(text.to_owned(), font, SHADOW);

    let size = main.size() + SHADOW_OFFSET;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    painter.galley(rect.min + SHADOW_OFFSET, shadow, SHADOW);
    painter.galley(rect.min, main, color);
}

fn foreground_pid() -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid as *mut u32));
        pid
    }
}

// 게임 세션의 음소거와 볼륨을 적용한다.
// 활성 시에는 설정한 원래 볼륨으로 맞추고 음소거를 해제한다. 게임 볼륨은 읽지 않는다.
fn apply(pids: &HashSet<u32>, active: bool, s: Settings) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;

        let mut first_error: Option<windows::core::Error> = None;

        for i in 0..sessions.GetCount()? {
            let control = match sessions.GetSession(i) {
                Ok(c) => c,
                Err(e) => {
                    log_error(&format!("세션 가져오기 실패: {e:?}"));
                    continue;
                }
            };

            let control2: IAudioSessionControl2 = match control.cast() {
                Ok(c) => c,
                Err(e) => {
                    log_error(&format!("세션 인터페이스 변환 실패: {e:?}"));
                    continue;
                }
            };

            let pid = match control2.GetProcessId() {
                Ok(p) => p,
                Err(e) => {
                    log_error(&format!("세션 PID 가져오기 실패: {e:?}"));
                    continue;
                }
            };

            if !pids.contains(&pid) {
                continue;
            }

            let volume: ISimpleAudioVolume = match control.cast() {
                Ok(v) => v,
                Err(e) => {
                    log_error(&format!("볼륨 인터페이스 변환 실패: {e:?}"));
                    continue;
                }
            };

            let result = if active {
                // 활성화: 설정한 원래 볼륨으로 맞추고 음소거를 해제한다.
                volume
                    .SetMasterVolume(s.restore_volume as f32 / 100.0, std::ptr::null())
                    .and_then(|_| volume.SetMute(false, std::ptr::null()))
            } else if s.mute {
                // 비활성화: 음소거한다.
                volume.SetMute(true, std::ptr::null())
            } else {
                // 비활성화: 설정한 볼륨으로 바꾸고 음소거를 해제한다.
                volume
                    .SetMute(false, std::ptr::null())
                    .and_then(|_| {
                        volume.SetMasterVolume(
                            s.inactive_volume as f32 / 100.0,
                            std::ptr::null(),
                        )
                    })
            };

            if let Err(e) = result {
                log_error(&format!("세션 오디오 적용 실패: {e:?}"));
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }

        if let Some(e) = first_error {
            return Err(e);
        }
    }

    Ok(())
}

// 어떤 경로로 빠져나가도 CoUninitialize가 호출되도록 묶는다.
struct ComGuard;

impl ComGuard {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn find_game_pids(sys: &System) -> HashSet<u32> {
    sys.processes()
        .iter()
        .filter(|(_, p)| p.name().eq_ignore_ascii_case(GAME_EXE))
        .map(|(pid, _)| pid.as_u32())
        .collect()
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
    let mut pids = {
        sys.refresh_processes();
        find_game_pids(&sys)
    };
    let mut last_key: Option<(bool, Settings)> = None;
    let mut last_error_msg: Option<String> = None;
    let mut last_scan = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        if last_scan.elapsed() > Duration::from_secs(SCAN_SECS) {
            sys.refresh_processes();
            pids = find_game_pids(&sys);
            last_scan = Instant::now();
            last_key = None;
        }

        if !pids.is_empty() {
            let active = pids.contains(&foreground_pid());
            let s = *settings.lock().unwrap();
            let key = (active, s);

            if last_key != Some(key) {
                match apply(&pids, active, s) {
                    Ok(()) => {
                        last_key = Some(key);
                        last_error_msg = None;
                    }
                    Err(error) => {
                        let msg = format!("오디오 적용 실패: {error:?}");
                        if last_error_msg.as_deref() != Some(msg.as_str()) {
                            log_error(&msg);
                            last_error_msg = Some(msg);
                        }
                    }
                }
            }
        }

        thread::sleep(Duration::from_millis(POLL_MS));
    }

    // 종료할 때 게임 볼륨을 설정한 원래 볼륨으로 되돌린다.
    if !pids.is_empty() {
        if let Err(error) = apply(&pids, true, *settings.lock().unwrap()) {
            log_error(&format!("종료 시 복구 실패: {error:?}"));
        }
    }
}

// 시작프로그램 등록 (HKCU Run 키)
fn is_startup_enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let expected = format!("\"{}\" --autostart", exe.display());
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(RUN_NAME))
        .map(|v| v == expected)
        .unwrap_or(false)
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

// 같은 이름의 뮤텍스가 이미 있으면 이미 실행 중인 것이다.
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

// eframe 명령은 숨겨진 창에 먹지 않아서 Windows API를 직접 쓴다.
fn find_settings_window() -> Option<HWND> {
    let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())).ok() }
}

fn show_settings_window() {
    if let Some(hwnd) = find_settings_window() {
        unsafe {
            // SW_SHOWNA: 창을 보이기만 하고 활성화하지 않는다.
            // 다른 창에서 입력 중인 한글 조합이 끊기지 않도록 하기 위함이다.
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }
    }
}
fn log_focus(tag: &str) {
    if !cfg!(debug_assertions) {
        return;
    }
    let fg = unsafe { GetForegroundWindow() };
    log_error(&format!("[focus] {tag}: foreground={fg:?}"));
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

fn log_path() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("alt_tab_mute_error.log")))
        .unwrap_or_else(|| std::path::PathBuf::from("alt_tab_mute_error.log"))
}
// 설정 파일 경로: %APPDATA%\AzurPromiliaAudioControl\config.txt
fn config_path() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let dir = base.join("AzurPromiliaAudioControl");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("config.txt")
}

// 파일이 없거나 잘못되어 있으면 기본값을 쓴다.
fn load_settings() -> Settings {
    let mut s = Settings {
		mute: true,
		inactive_volume: 10,
		restore_volume: 100,
		animation: true,
	};
    if std::fs::metadata(config_path()).map(|m| m.len() > 4096).unwrap_or(true) {
        return s;
    }
    let Ok(text) = std::fs::read_to_string(config_path()) else {
        return s;
    };

    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
			"animation" => s.animation = value == "1",
            "mute" => s.mute = value == "1",
            "inactive_volume" => {
                if let Ok(v) = value.parse::<u32>() {
                    s.inactive_volume = v.min(100);
                }
            }
            "restore_volume" => {
                if let Ok(v) = value.parse::<u32>() {
                    s.restore_volume = v.min(100);
                }
            }
            _ => {}
        }
    }
    s
}

// 설정을 파일에 저장한다. 실패해도 프로그램은 계속 돈다.
fn save_settings(s: Settings) {
    let text = format!(
		"mute={}\ninactive_volume={}\nrestore_volume={}\nanimation={}\n",
		if s.mute { 1 } else { 0 },
		s.inactive_volume,
		s.restore_volume,
		if s.animation { 1 } else { 0 }
	);
    let path = config_path();
    let tmp = path.with_extension("txt.tmp");
    let result = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = result {
        log_error(&format!("설정 저장 실패: {e}"));
    }
}

fn log_error<T: std::fmt::Display + ?Sized>(message: &T) {
    use std::io::Write;
    let path = log_path();
    if std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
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
    init_frames: u8, // initialized: bool 대신 사용
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe은 첫 프레임을 그린 뒤 창을 보여 준다.
        // 그래서 숨김은 두 번째 프레임에서 한 번만 실행한다.
        if self.init_frames < 2 {
            self.init_frames += 1;
            if self.init_frames == 2 {
                hide_settings_window();
            }
        }

        // X 버튼은 종료하지 않고 트레이로 숨긴다.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            hide_settings_window();
        }

        // 숨겨진 동안에는 그리기를 멈추고 0.5초마다 상태만 확인한다.
        let visible = ctx.input(|i| i.viewport().minimized != Some(true))
            && find_settings_window()
                .map(|hwnd| unsafe {
                    windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool()
                })
                .unwrap_or(false);
        if !visible {
            ctx.request_repaint_after(Duration::from_millis(500));
            return;
        }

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

		let animate = self.settings.lock().unwrap().animation;
		let time = ctx.input(|i| i.time);

		if animate {
			draw_stars(&painter, &self.stars, screen.min, screen.size(), time);
		}

		painter.rect_filled(screen.shrink(8.0), 14.0, PANEL);

		if animate {
			draw_meteors(&painter, screen.min, screen.size(), time);
			ctx.request_repaint_after(Duration::from_millis(ANIM_FRAME_MS));
		}

        let mut s = *self.settings.lock().unwrap();
        let mut changed = false;
        let mut startup = self.startup;
        let mut startup_changed = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(22.0, 18.0)))
            .show(ctx, |ui| {
                // 제목
                shadow_text(ui, "게임 소리 조절", FontId::new(20.0, title_font()), TEXT);
                shadow_text(ui, "AzurPromilia", FontId::new(12.0, FontFamily::Proportional), SUB);
                ui.add_space(18.0);

                // 게임 창이 비활성일 때
                ui.label(RichText::new("게임 창이 비활성일 때").size(12.0).color(SUB));
                ui.add_space(4.0);
                if ui
                    .checkbox(&mut s.mute, RichText::new("음소거").size(14.0).color(TEXT))
                    .changed()
                {
                    changed = true;
                }
                ui.add_enabled_ui(!s.mute, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("볼륨").size(12.0).color(SUB));
                        let slider = egui::Slider::new(&mut s.inactive_volume, 0..=100).suffix("%");
                        if ui.add(slider).changed() {
                            changed = true;
                        }
                    });
                });

                ui.add_space(14.0);

                // 게임 창이 활성일 때. 이 블록의 값이 실제로 적용되는 상태라서 강조색을 쓴다.
                ui.label(RichText::new("게임 창이 활성일 때").size(12.0).color(ACCENT));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("원래 볼륨").size(12.0).color(SUB));
                    let slider = egui::Slider::new(&mut s.restore_volume, 0..=100).suffix("%");
                    if ui.add(slider).changed() {
                        changed = true;
                    }
                });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                if ui
                    .checkbox(
                        &mut s.animation,
                        RichText::new("배경 애니메이션").size(13.0).color(TEXT),
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.add_space(8.0);

                if ui
                    .checkbox(
                        &mut startup,
                        RichText::new("Windows 시작 시 자동 실행").size(13.0).color(TEXT),
                    )
                    .changed()
                {
                    startup_changed = true;
                }
            });
        // 버전은 화면 좌하단에 고정해서 전경 레이어에 그린다.
        let fg = ctx.layer_painter(LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("version_label"),
        ));
        fg.text(
            Pos2::new(screen.min.x + 14.0, screen.max.y - 12.0),
            egui::Align2::LEFT_BOTTOM,
            concat!("v", env!("CARGO_PKG_VERSION")),
            FontId::new(10.0, FontFamily::Proportional),
            SUB,
        );

        if changed {
            *self.settings.lock().unwrap() = s;
            self.mute_item.set_checked(s.mute);
            save_settings(s);
        }

        if startup_changed {
            if set_startup(startup).is_ok() {
                self.startup = startup;
            } else {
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


    let settings = Arc::new(Mutex::new(load_settings()));
    let stop = Arc::new(AtomicBool::new(false));
    let monitor_handle: MonitorHandle = Arc::new(Mutex::new(None));

    {
        let (s, st) = (settings.clone(), stop.clone());
        *monitor_handle.lock().unwrap() = Some(thread::spawn(move || monitor(s, st)));
    }

    let (rgba, w, h) = load_rgba(include_bytes!("../assets/alt_tab_mute.png"));
    let tray_img = tray_icon::Icon::from_rgba(rgba.clone(), w, h).expect("아이콘 변환 실패");
    let window_icon = egui::IconData {
        rgba,
        width: w,
        height: h,
    };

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
        .with_inner_size([340.0, 320.0])
        .with_resizable(false)
        .with_visible(false)
        .with_active(false)
        .with_title(WINDOW_TITLE)
        .with_icon(window_icon),
    ..Default::default()
	};

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            setup_visuals(&cc.egui_ctx);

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
                    let mut s = settings_menu.lock().unwrap();
                    s.mute = !s.mute;
                    save_settings(*s);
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
				init_frames: 0,
			}))
        }),
    )
}