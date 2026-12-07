# Azur Promilia Audio Control

게임 창이 비활성화되면 게임 소리를 음소거하거나 줄이고, 다시 활성화되면 설정한 볼륨으로 되돌리는 Windows 트레이 프로그램입니다.

![license](https://img.shields.io/badge/license-MIT-blue)
![platform](https://img.shields.io/badge/platform-Windows%2010%2B-lightgrey)
![version](https://img.shields.io/badge/version-1.4.2-success)


## 목차

- [주요 기능](#주요-기능)
- [요구 사항](#요구-사항)
- [빠른 시작](#빠른-시작)
- [설정 항목](#설정-항목)
- [제거 방법](#제거-방법)
- [파일 위치](#파일-위치)
- [보안과 동작 범위](#보안과-동작-범위)
- [알려진 제한](#알려진-제한)
- [폰트](#폰트)
- [AI 사용 고지](#ai-사용-고지)
- [라이선스](#라이선스)

## 주요 기능

- 게임 창이 비활성화되면 게임 소리를 음소거하거나 설정한 볼륨으로 줄입니다.
- 게임 창을 다시 활성화하면 설정한 "원래 볼륨"으로 맞추고 음소거를 해제합니다.
- 다른 프로그램의 소리와 시스템 마스터 볼륨은 바꾸지 않습니다.
- 설정은 프로그램을 껐다 켜도 유지됩니다.
- Windows 시작 시 자동 실행을 설정할 수 있습니다.
- 제거 도구(`uninstall.exe`)로 프로그램 종료, 소리 복원, 설정 삭제를 한 번에 할 수 있습니다.

## 요구 사항

| 항목 | 내용 |
|---|---|
| 운영체제 | Windows 10 이상 |
| 대상 게임 | `AzurPromilia.exe` |

## 빠른 시작

별도 설치 과정은 없습니다.

1. 배포 zip 파일을 풉니다.
2. `azur_promilia_audio_control.exe`를 실행합니다.
3. 시스템 트레이에 아이콘이 나타납니다.
4. 게임을 실행한 뒤 다른 창으로 전환하면 게임 소리가 조절됩니다.

트레이 아이콘을 클릭하거나 메뉴의 **설정창 열기**를 선택하면 설정창이 열립니다. 설정창의 X 버튼은 프로그램을 끝내지 않고 트레이로 숨깁니다. 끝내려면 트레이 메뉴의 **종료**를 선택하세요.

## 설정 항목

| 항목 | 설명 |
|---|---|
| 게임 창이 비활성일 때 · 음소거 | 켜면 비활성 상태에서 게임 소리를 음소거합니다. |
| 게임 창이 비활성일 때 · 볼륨 | 음소거를 끈 경우 적용할 볼륨(0~100%)입니다. |
| 게임 창이 활성일 때 · 원래 볼륨 | 게임을 활성화하면 맞추는 볼륨(0~100%)입니다. |
| Windows 시작 시 자동 실행 | 로그인할 때 프로그램을 자동으로 실행합니다. |

## 제거 방법

1. 트레이 메뉴에서 프로그램을 종료합니다.
2. `uninstall.exe`를 실행하고 안내 창에서 **예**를 누릅니다.
3. 제거 도구가 아래 작업을 합니다.
   - 실행 중인 프로그램 종료
   - 게임 소리를 설정한 원래 볼륨으로 되돌리고 음소거 해제
   - Windows 시작 프로그램 등록 삭제
   - 설정 폴더와 오류 로그 삭제
4. 마지막으로 `azur_promilia_audio_control.exe`와 `uninstall.exe`를 직접 삭제합니다.

제거 도구는 위 항목만 건드립니다. 게임 파일과 게임 설정, 다른 프로그램, 시스템 오디오 설정은 바꾸지 않습니다.

## 파일 위치

| 파일 | 위치 |
|---|---|
| 설정 파일 | `%APPDATA%\AzurPromiliaAudioControl\config.txt` |
| 오류 로그 | 실행 파일과 같은 폴더의 `alt_tab_mute_error.log` |
| 이전 로그 | 로그가 1MB를 넘으면 `alt_tab_mute_error.log.old`로 옮깁니다. |

## 보안과 동작 범위

- 인터넷에 연결하지 않습니다.
- 게임 프로세스의 메모리를 읽거나 쓰지 않습니다.
- Windows 오디오 세션의 볼륨과 음소거 값만 바꿉니다.
- 레지스트리는 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`에서 `AzurPromiliaAudioControl` 값 하나만 만들고 지웁니다.

소스 코드는 이 저장소에 공개되어 있으며, 직접 빌드해서 확인할 수 있습니다.

배포 파일의 무결성은 SHA-256 해시로 확인할 수 있습니다.

```powershell
Get-FileHash .\azur_promilia_audio_control.exe -Algorithm SHA256
```

출력된 해시가 릴리스 노트에 적힌 값과 같은지 비교하세요.

## 알려진 제한

- 트레이 메뉴에서 정상 종료하면 게임 소리를 원래 볼륨으로 되돌립니다. 작업 관리자 등으로 강제 종료하면 되돌리지 못해서, 게임 소리가 음소거나 낮은 볼륨으로 남을 수 있습니다. 이때는 Windows 볼륨 믹서에서 게임 소리를 직접 조절하세요.
- 백신 프로그램이 자동 실행 등록이나 다른 프로세스의 오디오 제어를 의심해 경고할 수 있습니다. 소스 코드를 확인하거나 직접 빌드해서 사용할 수 있습니다.

## 폰트

이 프로그램은 「학교안심 별빛하늘」 폰트를 사용합니다.

- 저작권: KERIS (제작: 헤움디자인)
- 라이선스: SIL Open Font License 1.1
- 라이선스 원문: [`assets/OFL.txt`](assets/OFL.txt)

「학교안심 별빛하늘」은 KERIS의 상표입니다. 이 프로그램의 이름이나 배포물 이름으로 사용하지 않습니다.

## AI 사용 고지

이 프로젝트의 코드와 문서는 AI(Claude)의 도움을 받아 작성하고 수정했습니다. 최종 내용과 동작 확인은 작성자가 직접 했습니다.

## 라이선스

이 프로젝트의 코드는 MIT 라이선스를 따릅니다. 자세한 내용은 아래 원문을 보세요.

The MIT License (MIT)
Copyright © 2026 wisoot

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.