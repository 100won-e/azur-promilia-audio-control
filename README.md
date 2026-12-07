# Azur Promilia Audio Control

게임 창이 비활성화되면 게임 소리를 음소거하거나 줄이고, 다시 활성화되면 설정한 볼륨으로 되돌리는 Windows 트레이 프로그램입니다. 설치 없이 실행되는 포터블 exe로 배포합니다.

![license](https://img.shields.io/badge/license-MIT-blue)
![platform](https://img.shields.io/badge/platform-Windows%2010%2B-lightgrey)
![version](https://img.shields.io/badge/version-1.4.2-success)

> 이 프로그램은 비공식 팬 도구이며 게임사와 관련이 없습니다. 사용에 따른 책임은 이용자에게 있습니다. 게임 이용 약관에서 외부 프로그램 사용을 금지하는지 먼저 확인하세요.

<!-- 설정창 스크린샷을 여기에 넣으세요. 예: ![설정창](docs/settings.png) -->

## 한눈에 보기

- 게임 창을 벗어나면 게임 소리를 음소거하거나 설정한 볼륨으로 줄입니다.
- 게임 창을 다시 활성화하면 설정한 원래 볼륨으로 맞추고 음소거를 해제합니다.
- 다른 프로그램의 소리와 시스템 마스터 볼륨은 바꾸지 않습니다.
- 설정은 프로그램을 껐다 켜도 유지됩니다.

### 하지 않는 것

- 인터넷에 연결하지 않습니다.
- 게임 프로세스의 메모리를 읽거나 쓰지 않습니다.
- 게임 파일을 수정하거나 코드를 주입하지 않습니다.
- 레지스트리는 자동 실행 값 하나(`HKCU\...\Run\AzurPromiliaAudioControl`)만 만들고 지웁니다.

## 요구 사항

| 항목 | 내용 |
|---|---|
| 운영체제 | Windows 10 이상 |
| 대상 게임 | `AzurPromilia.exe` |

## 빠른 시작

1. 배포 zip을 풉니다.
2. `azur_promilia_audio_control.exe`를 실행합니다.
3. 시스템 트레이에 아이콘이 나타납니다.
4. 게임을 실행한 뒤 다른 창으로 전환하면 게임 소리가 조절됩니다.

설정창은 트레이 아이콘을 클릭하거나 메뉴의 **설정창 열기**로 엽니다. 설정창의 X 버튼은 프로그램을 끝내지 않고 트레이로 숨깁니다. 끝내려면 트레이 메뉴의 **종료**를 선택하세요.

## 설정 항목

| 항목 | 설명 |
|---|---|
| 게임 창이 비활성일 때 · 음소거 | 켜면 비활성 상태에서 게임 소리를 음소거합니다. |
| 게임 창이 비활성일 때 · 볼륨 | 음소거를 끈 경우 적용할 볼륨(0~100%)입니다. |
| 게임 창이 활성일 때 · 원래 볼륨 | 게임을 활성화하면 맞추는 볼륨(0~100%)입니다. |
| Windows 시작 시 자동 실행 | 로그인할 때 프로그램을 자동으로 실행합니다. |

트레이 메뉴의 **창 비활성 시 음소거**로도 음소거 값을 바꿀 수 있습니다.

## 동작 방식

1. 실행 중인 `AzurPromilia.exe`를 3초마다 찾습니다.
2. 0.2초마다 맨 앞 창이 게임 창인지 확인합니다.
3. 게임 창이 활성화되면 게임 오디오 세션의 볼륨을 원래 볼륨으로 맞추고 음소거를 해제합니다.
4. 게임 창이 비활성화되면 설정에 따라 음소거하거나 볼륨을 바꿉니다.

Windows 오디오 세션의 볼륨과 음소거 값만 바꿉니다. 게임 소리 외의 오디오 설정은 건드리지 않습니다.

## 파일 위치

| 파일 | 위치 |
|---|---|
| 설정 파일 | `%APPDATA%\AzurPromiliaAudioControl\config.txt` |
| 오류 로그 | 실행 파일과 같은 폴더의 `alt_tab_mute_error.log` |
| 이전 로그 | 로그가 1MB를 넘으면 `alt_tab_mute_error.log.old`로 옮깁니다. |

## 제거 방법

1. 트레이 메뉴에서 프로그램을 종료합니다.
2. `uninstall.exe`를 실행하고 안내 창에서 **예**를 누릅니다.
3. 제거 도구가 아래 작업을 합니다.
   - 실행 중인 프로그램 종료
   - 게임 소리를 설정한 원래 볼륨으로 맞추고 음소거 해제
   - 시작 프로그램 등록 삭제
   - 설정 폴더와 오류 로그 삭제
4. `azur_promilia_audio_control.exe`와 `uninstall.exe`를 직접 삭제합니다.

제거 도구는 위 항목만 건드립니다. 게임 파일과 게임 설정, 다른 프로그램, 시스템 오디오 설정은 바꾸지 않습니다.

## 직접 빌드

Rust 툴체인(stable)과 Windows 빌드 도구가 필요합니다.

```powershell
git clone https://github.com/100won-e/azur-promilia-audio-control.git
cd azur-promilia-audio-control
cargo build --release
```

`target\release\`에 `azur_promilia_audio_control.exe`와 `uninstall.exe`가 생성됩니다.

## 파일 구성

| 파일 | 내용 |
|---|---|
| `src/main.rs` | 메인 프로그램: 모니터링, 설정창, 트레이 |
| `src/bin/uninstall.rs` | 제거 도구 |
| `build.rs` | exe 아이콘과 버전 정보 |
| `assets/` | 아이콘, 글꼴, 글꼴 라이선스(`OFL.txt`) |

## 글꼴

화면 글꼴은 「학교안심 별빛하늘」(저작권 KERIS, 제작 헤움디자인)을 사용합니다. 글꼴 파일은 exe 안에 넣어 두고 이 프로그램 안에서만 불러오므로, 따로 설치할 필요가 없습니다. 글꼴 파일에 없는 한글은 Windows 맑은 고딕으로 표시합니다.

글꼴은 SIL Open Font License 1.1이며, 라이선스 전문은 `assets/OFL.txt`에 있습니다.

「학교안심 별빛하늘」은 KERIS의 상표입니다. 이 프로그램의 이름이나 배포물 이름으로 사용하지 않습니다.

## 보안과 무결성

- 소스 코드는 이 저장소에 공개되어 있으며, 직접 빌드해서 확인할 수 있습니다.
- 배포 파일의 SHA-256 해시는 릴리스 노트에 적혀 있습니다. 받은 파일의 해시가 같은지 확인하세요.

```powershell
Get-FileHash .\azur_promilia_audio_control.exe -Algorithm SHA256
Get-FileHash .\uninstall.exe -Algorithm SHA256
```

## 알려진 제한

- 작업 관리자 등으로 프로그램을 강제 종료하면, 그 순간 게임 소리를 되돌리지 못합니다. 소리가 음소거나 낮은 볼륨으로 남아 있으면 Windows 볼륨 믹서에서 직접 조절하세요. 다음에 게임 창을 활성화하면 설정한 원래 볼륨으로 맞춰집니다.
- 백신 프로그램이 자동 실행 등록이나 다른 프로세스의 오디오 제어를 의심해 경고할 수 있습니다.

## AI 사용 고지

이 프로젝트의 코드와 문서는 AI(Claude)의 도움을 받아 작성하고 수정했습니다. 최종 내용과 동작 확인은 작성자가 직접 했습니다.

## 라이선스

- 코드: MIT License (`LICENSE`)
- 글꼴: SIL Open Font License 1.1 (`assets/OFL.txt`)

```
The MIT License (MIT)
Copyright © 2026 wisoot
...
```

전문은 `LICENSE` 파일을 참고하세요.