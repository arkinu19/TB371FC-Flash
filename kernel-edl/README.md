# TB371FC Flash v1.1.0 · 커널 EDL 패치

[EDL 릴리즈](https://github.com/arkinu19/TB371FC-OneUI9/releases/tag/kernel-edl-2) · [원본 Kernel OTA 2](https://github.com/arkinu19/TB371FC-OneUI9-OTA/releases/tag/kernel-ota-2)

| Flash 표시 | 입력 패키지 |
| --- | --- |
| R9.3 커널 패치 · OneUI9-Original #1 | TB371FC-stock.kota |
| R9.3 커널 패치 · OneUI9-KSU-Original #13 | TB371FC-ksu.kota |
| R10 커널 패치 · OneUI9-Optimized #18 | TB371FC-nonroot.kota |
| R10 커널 패치 · OneUI9-KSU-Optimized #17 | TB371FC-ksunext.kota |

중요한 데이터를 백업하고 진행 중인 OTA 작업을 마치세요. Android 부팅 후 USB 디버깅을 승인한 TB371FC 한 대만 연결합니다. Flash 탭에서 **GitHub Releases**를 선택하고 커널 이름을 확인한 뒤 다운로드와 검증을 진행하세요. EDL 전송은 별도 확인이 필요합니다. 전송 중 연결을 유지하세요. 실기기 EDL 전송 및 부팅은 이 버전의 PC 시험 범위에 포함되지 않았습니다.

Flash는 부트로더가 잠긴 상태에서 정상적으로 검증된 A 슬롯과 현재 커널 버전을 확인합니다. 부팅 정보가 서명 목록과 일치하면 설치 기반에 따라 r5, r43, r7, r93 중 하나를 선택합니다. ROM 표시 이름만으로 기반을 선택하지 마세요. 알 수 없는 조합, 동일 커널 재설치, 수동 9008 연결은 거부됩니다. 각 XML은 boot_a와 vbmeta_a만 기록합니다. 커널 교체는 ROM을 업그레이드하거나 KernelSU 앱과 모듈을 설치하지 않습니다.

![Flash v1.1.0의 커널 패치 4종 미리보기](flash-ko.png)

### 최소 창에서 확인한 커널 목록

800 × 424 · [한국어](small-ko.png) · [English](small-en.png) · [日本語](small-ja.png) · [简体中文](small-zh-CN.png) · [繁體中文](small-zh-TW.png) · [Tiếng Việt](small-vi.png) · [Русский](small-ru.png)

## GitHub 목록

Flash는 앱을 시작할 때, 90초마다, 사용자가 새로고침할 때 [펌웨어 저장소](https://github.com/arkinu19/TB371FC-OneUI9/releases)의 일반 릴리즈에서 tb371fc-flash-v1.json과 첨부파일 정보를 확인합니다. 항목의 추가·삭제와 언어별 이름 변경은 해당 릴리즈의 목록에서 관리합니다. ZIP 이름, 크기, SHA-256도 GitHub 첨부파일과 일치해야 합니다.

목록의 kernel_index에는 원본 kernel_manifest.kmi가 서명과 함께 들어 있습니다. Flash는 공개키로 서명을 확인하고, 설치 전에 이미지 해시와 XML의 두 파티션 범위를 대조합니다. 지원하는 EDL 구조와 서명키를 유지하면 이름과 패키지 목록을 바꿀 때 실행 파일을 다시 빌드할 필요가 없습니다.

## PC에서 다시 만들기

원본 릴리즈의 네 .kota와 kernel_manifest.kmi를 같은 폴더에 받습니다. Python 3.10 이상과 cryptography가 필요합니다. 프로젝트 루트에서 아래 명령을 실행합니다. 출력 폴더는 새 경로를 지정하세요.

~~~powershell
python kernel-edl/build.py D:\KernelOTA2 D:\KernelEDL2
$env:TB371FC_KERNEL_PARTS = 'D:\KernelEDL2'
cargo test --locked prepare_four_kernel_archives -- --ignored
~~~

[빌드 도구](build.py)는 내장된 공개키로 색인 서명을 확인하고 각 입력 크기와 SHA-256을 대조합니다. 원본 이미지를 그대로 유지하고 같은 이미지의 중복 저장을 피합니다. 출력 ZIP의 SHA-256이 [승인 목록](tb371fc-flash-v1.json)과 일치해야 합니다. 압축 도구 버전 차이로 해시가 바뀌면 다시 검토하세요.

## English

Finish pending updates and back up the tablet. Use Flash v1.1.0 with one authorized TB371FC running Android. The program requires a locked, verified slot A and a known boot digest and kernel version. It selects one matching pair from the four installation bases. Only boot_a and vbmeta_a are written. Manual 9008 entry and reinstalling the current kernel are blocked. The PC tests cover package selection and extraction. Hardware flashing and boot were not tested for this release.
