#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashSet;
use std::path::PathBuf;

use sysinfo::System;
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
use winreg::RegKey;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MESSAGEBOX_STYLE,
};

const APP_EXE: &str = "azur_promilia_audio_control.exe";
const GAME_EXE: &str = "AzurPromilia.exe";
const APP_TITLE: &str = "Azur Promilia Audio Control";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "AzurPromiliaAudioControl";
const LOG_NAME: &str = "alt_tab_mute_error.log";
const CONFIG_NAME: &str = "config.txt";
const DEFAULT_RESTORE_VOLUME: u32 = 100;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn show_message(text: &str, style: MESSAGEBOX_STYLE) {
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            PCWSTR(wide(text).as_ptr()),
            PCWSTR(wide(APP_TITLE).as_ptr()),
            style,
        );
    }
}

fn confirm() -> bool {
    let text = "Azur Promilia Audio Control을 제거할까요?\n\n\
[먼저 하는 일]\n\
- 실행 중인 프로그램 종료\n\
- 게임 소리를 설정한 원래 볼륨으로 되돌리고 음소거 해제\n\n\
[지워지는 항목]\n\
- 시작 프로그램 등록 (레지스트리 HKCU\\...\\Run)\n\
- 설정 파일 (%APPDATA%\\AzurPromiliaAudioControl)\n\
- 오류 로그 (alt_tab_mute_error.log)\n\n\
[건드리지 않는 항목]\n\
- 게임 파일과 게임 설정\n\
- 다른 프로그램과 시스템 설정\n\
- 게임 소리 외의 오디오 설정\n\n\
[직접 지워야 하는 항목]\n\
- azur_promilia_audio_control.exe\n\
- uninstall.exe\n\n\
이 프로그램은 인터넷에 연결하지 않으며, 게임 프로세스의 메모리를 읽거나 쓰지 않습니다. \
게임 소리는 Windows 오디오 세션의 볼륨과 음소거 값만 바꿉니다.\n\n\
이 작업은 되돌릴 수 없습니다. 계속할까요?";

    unsafe {
        MessageBoxW(
            HWND::default(),
            PCWSTR(wide(text).as_ptr()),
            PCWSTR(wide(APP_TITLE).as_ptr()),
            MB_YESNO | MB_ICONWARNING,
        ) == IDYES
    }
}

// %APPDATA%\AzurPromiliaAudioControl
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join("AzurPromiliaAudioControl"))
}

// 설정 파일에서 restore_volume만 읽는다. 없거나 잘못되면 기본값 100을 쓴다.
fn read_restore_volume() -> u32 {
    let Some(dir) = config_dir() else {
        return DEFAULT_RESTORE_VOLUME;
    };
    let path = dir.join(CONFIG_NAME);

    let Ok(meta) = std::fs::metadata(&path) else {
        return DEFAULT_RESTORE_VOLUME;
    };
    if meta.len() > 4096 {
        return DEFAULT_RESTORE_VOLUME;
    }

    let Ok(text) = std::fs::read_to_string(&path) else {
        return DEFAULT_RESTORE_VOLUME;
    };

    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "restore_volume" {
                if let Ok(v) = value.trim().parse::<u32>() {
                    return v.min(100);
                }
            }
        }
    }
    DEFAULT_RESTORE_VOLUME
}

// 실행 중인 프로그램을 종료한다. 실패한 PID가 있으면 오류로 돌려준다.
fn stop_app() -> Result<(), String> {
    let mut sys = System::new();
    sys.refresh_processes();

    let mut failed = Vec::new();
    for p in sys.processes().values() {
        if p.name().eq_ignore_ascii_case(APP_EXE) && !p.kill() {
            failed.push(p.pid().to_string());
        }
    }

    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("프로그램 종료 실패 (PID {})", failed.join(", ")))
    }
}

fn game_pids() -> HashSet<u32> {
    let mut sys = System::new();
    sys.refresh_processes();
    sys.processes()
        .iter()
        .filter(|(_, p)| p.name().eq_ignore_ascii_case(GAME_EXE))
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

// 게임 오디오 세션을 원래 볼륨으로 맞추고 음소거를 해제한다.
fn restore_game_audio(pids: &HashSet<u32>, restore: u32) -> windows::core::Result<()> {
    if pids.is_empty() {
        return Ok(());
    }

    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let result = restore_sessions(pids, restore);
    unsafe {
        CoUninitialize();
    }
    result
}

fn restore_sessions(pids: &HashSet<u32>, restore: u32) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;

        let mut first_error: Option<windows::core::Error> = None;

        for i in 0..sessions.GetCount()? {
            let Ok(control) = sessions.GetSession(i) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = control2.GetProcessId() else {
                continue;
            };
            if !pids.contains(&pid) {
                continue;
            }
            let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                continue;
            };

            let result = volume
                .SetMasterVolume(restore as f32 / 100.0, std::ptr::null())
                .and_then(|_| volume.SetMute(false, std::ptr::null()));

            if let Err(e) = result {
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }

        match first_error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

// 시작 프로그램 등록을 지운다. 등록이 없으면 성공으로 본다.
fn remove_startup() -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS)
        .map_err(|e| format!("시작 프로그램 등록 열기 실패: {e}"))?;

    match key.delete_value(RUN_NAME) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("시작 프로그램 등록 삭제 실패: {e}")),
    }
}

// 설정 폴더를 지운다. 폴더가 없으면 성공으로 본다.
fn remove_config_dir() -> Result<(), String> {
    let dir = config_dir().ok_or_else(|| "APPDATA 경로를 찾지 못했어요".to_string())?;

    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("설정 폴더 삭제 실패: {e}")),
    }
}
// exe 옆의 오류 로그와 이전 로그(.log.old)를 지운다. 없으면 성공으로 본다.
fn remove_log() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("실행 경로 확인 실패: {e}"))?;
    let Some(dir) = exe.parent() else {
        return Ok(());
    };

    // 이전 로그는 실패해도 제거를 막지 않는다.
    let _ = std::fs::remove_file(dir.join("alt_tab_mute_error.log.old"));

    match std::fs::remove_file(dir.join(LOG_NAME)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("오류 로그 삭제 실패: {e}")),
    }
}

fn main() {
    if !confirm() {
        return;
    }

    let mut errors: Vec<String> = Vec::new();

    // 1. 프로그램을 먼저 끈다. 끈 뒤에 소리를 되돌려야 프로그램이 다시 음소거하지 않는다.
    if let Err(e) = stop_app() {
        errors.push(e);
    }

    // 2. 설정 파일을 지우기 전에 복원 값을 읽고, 게임 소리를 되돌린다.
    let restore = read_restore_volume();
    if let Err(e) = restore_game_audio(&game_pids(), restore) {
        errors.push(format!("게임 소리 복원 실패: {e}"));
    }

    // 3. 등록과 파일을 지운다.
    if let Err(e) = remove_startup() {
        errors.push(e);
    }
    if let Err(e) = remove_config_dir() {
        errors.push(e);
    }
    if let Err(e) = remove_log() {
        errors.push(e);
    }

    if errors.is_empty() {
        show_message(
            "제거가 끝났어요.\n\n\
[지운 항목]\n\
- 프로그램 종료\n\
- 게임 소리 복원\n\
- 시작 프로그램 등록\n\
- 설정 파일과 오류 로그\n\n\
[남아 있는 항목]\n\
- azur_promilia_audio_control.exe\n\
- uninstall.exe\n\n\
위 두 파일을 직접 지우면 완전히 제거됩니다.",
            MB_OK | MB_ICONINFORMATION,
        );
    } else {
        let text = format!(
            "일부 항목을 완료하지 못했어요.\n\n{}\n\n\
아래 항목을 직접 확인하세요.\n\
- 실행 중인 프로그램\n\
- 게임 소리 (음소거 상태인지)\n\
- Windows 시작 프로그램 등록\n\
- %APPDATA%\\AzurPromiliaAudioControl 폴더",
            errors.join("\n")
        );
        show_message(&text, MB_OK | MB_ICONWARNING);
    }
}