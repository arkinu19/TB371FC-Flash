**[한국어](README.md)** · [English](docs/README.en.md) · [日本語](docs/README.ja.md) · [简体中文](docs/README.zh-CN.md) · [繁體中文](docs/README.zh-TW.md) · [Tiếng Việt](docs/README.vi.md) · [Русский](docs/README.ru.md)

# TB371FC Flash

## v1.5.1 검사와 전송 대기

PC 검사, 9008 연결 대기, 로더 전송 및 기록 전 읽기는 자동으로 시간 초과되지 않습니다. 작업 로그 오른쪽의 중단 버튼으로 취소할 수 있습니다. 이미 EDL에 진입했다면 기기가 9008 모드에 남을 수 있습니다. 파티션 기록과 사후 검증은 중단할 수 없습니다. USB 연결 및 전원을 유지하세요.

## v1.5.0 커널과 강제 업데이트

Original과 KSU 목록에서 순정 및 V1~V4를 최신 버전부터 표시합니다. 서명된 KOTA3 목록의 9·12·13열 형식을 지원합니다. 새 공개 릴리스도 같은 형식과 설치 조건을 충족하면 자동으로 표시됩니다. 버전명을 알 수 없으면 빌드 번호로 구분합니다.

V4는 Original #49와 KSU Next #48입니다. R11.3 일반과 R12 강제 업데이트 이후에는 r93, R11.3 WQDB 전용에는 r113을 선택하세요. 13열 목록은 쓰기 전에 기기 vbmeta 계열과 대상 계열을 대조합니다.

[R12 078 강제 업데이트](https://github.com/arkinu19/TB371FC-OneUI9/releases/tag/oneui9-force-r12-078-k49)는 시스템까지 비루팅 #49 조합으로 교체합니다. 실기 미검증이며 부팅 실패와 데이터 손실 위험이 있으므로 개인 파일을 먼저 백업하세요. 커널만 바꾸려면 커널 설치 메뉴를 사용하세요.

## v1.4.3 커널 버전과 설치 기반

- 커널 설치에서 Original과 KSU를 구분합니다. 지원하는 서명된 EDL과 공개 커널 OTA를 함께 조회합니다. 설치할 때는 서명 목록에 지정된 파일과 크기, 해시를 확인하고 TB371FC용 XML로 boot_a와 vbmeta_a만 준비합니다.
- 표시 버전은 패키지의 display_version 양의 정수 또는 GitHub 제목의 Optimized vN에서 읽습니다. 첫 공개판에 버전이 없고 다음 공개판이 V2인 경우에만 첫 버전을 V1으로 표시합니다. 정식 이미지와 일치하는 로컬 테스트 패키지는 같은 표시 버전을 쓸 수 있습니다. 빌드 번호로 버전을 추정하지 않습니다.
- Kernel Maker는 receipt.json의 display_version을 우선하고, 없으면 가까운 vN.x 또는 kernel-vN 폴더에서 읽습니다. 제작 스크립트는 --display-version N도 지원합니다. 버전과 설치 가능 여부는 별개입니다. 통합 시스템·vendor 시험본을 커널 단독으로 사용하지 마세요.
- Android USB 디버깅이 승인된 기기는 확인 창에서 vendor 크기를 읽어 기반 후보를 보여줍니다. 같은 크기의 기종별 구성은 구분할 수 없습니다. 실제 설치 이력에 맞게 선택하세요. 9008 모드에서는 자동 감지가 불가능합니다.
- OTA 저장소의 TB371FC_OneUI<버전>_R<버전>_EDL_Delta_Updater.zip은 단일 ZIP 기준으로 파일명과 내부 폴더명이 일치해야 하며, bases_manifest.json과 해당 XML이 필요합니다. 일반 Android OTA ZIP은 표시하지 않습니다. 보조 저장소는 자동 갱신 시 10분간 캐시합니다. 새로고침 버튼은 다시 조회합니다.



USB 진단 로그 · v1.4.1

파일 검증이나 EDL 설치를 시작하면 실행 폴더의 logs 폴더에 diagnostic-*.log가 생깁니다. 실행 폴더에 쓸 수 없으면 %LOCALAPPDATA%\TB371FC-Flash\logs, 이후 %TEMP%\TB371FC-Flash\logs 순서로 시도합니다. 작업 로그에서 ‘진단 로그’ 옆의 경로를 확인하세요. 중단 시 해당 시도의 진단 파일을 첨부하세요. 원본 시리얼, 전체 USB 식별자와 사용자 경로는 진단 파일에 기록하지 않습니다. 실제 쓰기 로그 flash-*.log는 기존 위치에 별도로 저장됩니다.

Flash → 시스템 재설치 / 업데이트 EDL 플래싱 / 커널 설치
실행 파일 옆에 profiles, tools, driver 폴더를 유지하세요. 새 패키지 등록 방법은 GITHUB-등록.md를 참고하세요.

Lenovo **TB371FC** 전용 Windows x64 펌웨어 플래셔입니다. Rust와 egui로 만들었습니다.

[Windows용 ZIP 다운로드](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [릴리스 및 SHA-256](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [펌웨어 저장소](https://github.com/arkinu19/TB371FC-OneUI9)

> **설치 전에 데이터를 백업하세요.** 전체 설치, 순정 복원, 부트로더 잠금 변경은 데이터를 지울 수 있습니다. 수동 9008 모드에서는 모델을 자동 판별할 수 없습니다. 다른 Android 기기를 분리하고 대상이 TB371FC인지 직접 확인하세요.

[로컬 테스트 커널 설치 및 제작](kernel-edl/README.md)

## 테스트 커널에서 정식 커널로 복구 · v1.4.2

1. 진행 중인 OTA를 마치고 데이터를 백업하세요. 다른 Android 기기와 9008 장치를 분리하고 대상 TB371FC 한 대만 연결하세요.
2. Flash → 커널 설치 → GitHub Releases에서 해당 롬과 호환되는 정식 커널 EDL 패키지를 선택하세요. 기존 커널의 해시나 등록 여부는 확인하지 않습니다. 설치할 패키지의 서명, 이미지 해시와 파티션 기록 범위는 검증합니다.
3. 지원 기반이 하나면 자동으로 선택됩니다. 여러 개면 실제 전체 설치 이력에 맞는 기반을 직접 선택해야 합니다. OTA 후 표시된 롬 버전만으로는 기반을 판단할 수 없습니다. 잘못 선택하면 부팅되지 않을 수 있으므로 확실하지 않으면 중단하세요.
4. Android에서 시작할 때는 USB 디버깅을 승인하세요. 기종과 보드, 활성 A 슬롯, 부트로더 잠금, 부팅 완료 및 전원 상태를 확인합니다. 이미 9008에 연결됐다면 기종과 활성 슬롯을 자동 확인할 수 없습니다. TB371FC와 A 슬롯을 직접 확인하고 동의 후 해당 COM 포트를 승인하세요. 선택한 기반의 boot_a와 vbmeta_a를 기록하는 동안 케이블을 분리하지 마세요.

기존 순정 커널 복원 메뉴(stock_kernel)는 ADB 승인 후에만 사용할 수 있습니다. 여러 기반이 있으면 직접 선택하세요.

![Flash 탭 미리보기](docs/flash.png)

## 시작하기

1. [릴리스](https://github.com/arkinu19/TB371FC-Flash/releases/latest)에서 **TB371FC-Flash-Windows-x64.zip**을 받아 쓰기 가능한 새 폴더에 압축을 풉니다.
2. `profiles`, `tools`와 `driver` 폴더를 실행 파일 옆에 둔 상태로 `TB371FC-Flash.exe`를 실행합니다. 9008 드라이버가 없으면 상단 설치 버튼을 누르고 Windows 관리자 권한 요청을 확인합니다.
3. **Flash** 탭에서 현재 기기에 맞는 패키지와 설치 조건을 확인합니다. 다운로드와 SHA-256 검증만 먼저 실행할 수 있습니다. GitHub에 파일이 없는 항목은 일치하는 로컬 ZIP이나 분할 파일이 필요합니다.
   - 처음 설치할 때 검증된 압축 해제본을 저장 폴더의 `prepared-*`에 보관합니다. 다음 설치에서는 같은 Windows 계정에서 파일 목록·크기·변경 시각과 패키지 정보가 일치하면 ZIP 검증과 압축 해제를 생략합니다. 공간이 필요하면 앱 종료 후 해당 폴더를 삭제하세요.
4. 설치할 때는 안내와 데이터 삭제 가능성을 확인하고 동의란에 체크합니다. ADB 전환 시 같은 USB 포트를 유지하세요. 수동 9008 연결은 감지된 COM 포트를 30초 안에 확인해야 합니다.
5. 쓰기 중에는 USB를 분리하거나 앱을 강제 종료하지 마세요. 완료 후 태블릿이 부팅되는지 확인합니다. 결과가 불분명하면 재시도 전에 저장 폴더의 `flash-*.log`를 확인하세요.

### 연결과 전송

전체 설치 전에 실제 로더로 XML과 이미지 경로를 시뮬레이션합니다. 이 단계에서는 기기에 쓰지 않습니다. R5 동봉 PS1의 설치 후 리락 단계는 Flash에서 별도 작업입니다. EDL 전송 완료가 리락이나 부팅 성공을 뜻하지 않습니다. 부트로더 잠금 변경은 데이터를 지울 수 있습니다.

신규 전체 설치는 등록 파일의 boot_lun 설정을 따릅니다. 기존 릴리스 호환 정보는 profiles 폴더에 있습니다.

| 단계 | 동작 |
| --- | --- |
| ADB, Fastboot, 9008 | 약 1초마다 상태 조회. 잠금 변경 중에는 자동 조회를 일시 중지 |
| ADB에서 EDL로 전환 | 전환 전후 USB 위치가 달라도 9008 한 대만 허용하며, 전송 직전에 선택한 장치를 다시 확인 |
| 9008 연결 | 시간제한 없이 대기. 90초 이후 연결되면 COM 포트 재확인 |
| Sahara 로더 전송 | 시간제한 없이 대기. 기록 전 로더 중단 가능 |
| 파티션 쓰기 | 60초 동안 진행률이 오르지 않으면 경고하고 이후 30초마다 안내. 자동 강제 종료 없음 |

EDL 전환 중 다른 9008 장치가 먼저 연결되면 그 장치가 선택될 수 있습니다. 작업이 끝날 때까지 대상 한 대만 연결하세요. 부트로더를 다시 잠그기 전에 설치된 펌웨어가 잠금 상태에서 부팅할 수 있는지 확인하세요.

## 펌웨어와 소스

이 저장소는 플래셔 소스와 Windows 릴리스를 관리합니다. 앱은 기존 [펌웨어 카탈로그](https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher)와 해당 저장소의 일반 릴리스를 시작 시와 90초마다 조회합니다. ROM 이미지, 개인별 `sn.img`, 사용자 설정과 로그는 소스에 포함하지 않습니다.

### Windows에서 빌드

Windows x64, Rust MSVC 도구 모음, MSVC C++ 빌드 도구와 Windows SDK가 필요합니다. v1.2.0은 Rust 1.100.1로 검증했습니다.

```powershell
git clone https://github.com/arkinu19/TB371FC-Flash.git
Set-Location TB371FC-Flash
cargo test --locked
cargo build --release --locked
.\target\release\TB371FC-Flash.exe --ui-smoke
```

`--ui-smoke`는 기기 명령을 보내지 않고 UI를 열었다가 닫습니다. 일반 사용 시에는 **같은 버전**의 Windows ZIP에서 `profiles`, `tools`와 `driver` 폴더를 빌드한 EXE 옆에 복사하세요. 앱은 펌웨어 ZIP에서 Windows 실행 파일을 가져오지 않으며 플래싱에 사용하는 로더와 도구의 해시를 검사합니다.

기본 테스트는 별도 ROM 없이 실행됩니다. 실제 펌웨어 ZIP, 성공 로그, USB 장치 또는 Windows 드라이버 상태가 필요한 검사는 선택 항목입니다. [검증 방법과 포함 파일](docs/verification.md)을 참고하세요.
