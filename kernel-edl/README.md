# TB371FC Flash v1.4.3 · 커널 EDL 패치

## v1.4.3 커널 버전과 설치 기반

- 커널 설치에서 Original과 KSU를 구분합니다. 지원하는 서명된 EDL과 공개 커널 OTA를 함께 조회합니다. 설치할 때는 서명 목록에 지정된 파일과 크기, 해시를 확인하고 TB371FC용 XML로 boot_a와 vbmeta_a만 준비합니다.
- 표시 버전은 패키지의 display_version 양의 정수 또는 GitHub 제목의 Optimized vN에서 읽습니다. 첫 공개판에 버전이 없고 다음 공개판이 V2인 경우에만 첫 버전을 V1으로 표시합니다. 정식 이미지와 일치하는 로컬 테스트 패키지는 같은 표시 버전을 쓸 수 있습니다. 빌드 번호로 버전을 추정하지 않습니다.
- Kernel Maker는 receipt.json의 display_version을 우선하고, 없으면 가까운 vN.x 또는 kernel-vN 폴더에서 읽습니다. 제작 스크립트는 --display-version N도 지원합니다. 버전과 설치 가능 여부는 별개입니다. 통합 시스템·vendor 시험본을 커널 단독으로 사용하지 마세요.
- Android USB 디버깅이 승인된 기기는 확인 창에서 vendor 크기를 읽어 기반 후보를 보여줍니다. 같은 크기의 기종별 구성은 구분할 수 없습니다. 실제 설치 이력에 맞게 선택하세요. 9008 모드에서는 자동 감지가 불가능합니다.
- OTA 저장소의 TB371FC_OneUI<버전>_R<버전>_EDL_Delta_Updater.zip은 단일 ZIP 기준으로 파일명과 내부 폴더명이 일치해야 하며, bases_manifest.json과 해당 XML이 필요합니다. 일반 Android OTA ZIP은 표시하지 않습니다. 보조 저장소는 자동 갱신 시 10분간 캐시합니다. 새로고침 버튼은 다시 조회합니다.


TB371FC Kernel Maker
Flash 2.0부터 Windows ZIP에 들어 있지 않습니다. 필요하면 이 폴더의 소스로 직접 만드세요.

1. TB371FC-KernelMaker.exe를 실행하면 work/kernel-v3 아래에서 boot.img, vbmeta.img, receipt.json이 갖춰진 폴더를 찾습니다. 다른 위치는 폴더 선택으로 지정합니다.
2. 목록에서 버전, 커널 종류, 빌드 번호, 설치 기반과 원본 경로를 확인합니다. 제작 가능은 입력 형식이 맞는다는 뜻입니다. AVB 검증을 마친 신뢰할 수 있는 빌드만 선택하세요.
3. 서명 및 패키지 만들기를 누르고 확인합니다. 기존 Windows 커널 목록 서명 키가 필요하며 키를 새로 만들지 않습니다. 결과는 packages/Test-Kernels에 따로 저장합니다.
4. Flash에서 열기를 누르면 해당 패키지가 선택됩니다. 생성과 열기만으로 기기에 기록하지 않습니다. 실제 전송은 별도 동의가 필요합니다.
실제 설치 기반과 서명된 커널 목록을 확인하세요. OTA 후에는 표시된 롬 버전만으로 기반을 판단할 수 없습니다.

제작 도구 소스는 maker.py와 discover.py입니다. kernel-edl에서 빌드할 때는 Python 3.13, tkinter, cryptography, PyInstaller를 사용합니다.

```powershell
python -m PyInstaller --onefile --windowed --name TB371FC-KernelMaker --add-data "kernel-public.txt;." --add-data "kernel-public.blob;." maker.py
```

## 로컬 테스트 커널

Flash → 커널 설치 → 출처 → 테스트 커널 · 로컬에서 tb371fc-flash-v1.json과 .zip.001이 함께 있는 폴더 경로를 붙여넣고 새로고침합니다. [TEST] 표시의 종류, 빌드 번호, 설치 기반을 확인하고 병합 및 검증을 누릅니다. 검증 작업은 기기를 변경하지 않습니다. 설치는 별도의 EDL 확인이 필요합니다.

아래 정식 커널 복구 안내에서 연결 조건과 설치 기반 선택 방법을 확인하세요.

### 제작자용

Python 3.10 이상 및 cryptography가 필요합니다. 아래 명령은 소스 루트 기준입니다. 출력 폴더는 매번 새 경로를 사용합니다.

이미 서명된 KOTA3 및 .kota가 있다면 아래처럼 바로 변환합니다.

```powershell
python kernel-edl/build.py kernel_manifest.kmi flash-test21 --family nonroot --build 21 --kota TB371FC-nonroot.kota
```

새 AVB 검증 완료 이미지 쌍은 아래 예시처럼 준비합니다. 입력 폴더에 boot.img, vbmeta.img, receipt.json이 필요합니다. 기반, 종류, 빌드 번호, 커널 버전 문자열은 실제 빌드에 맞게 바꿉니다. 이 도구는 영수증과 크기, 해시를 대조합니다. 원본 빌드의 AVB 검증을 먼저 마쳐야 합니다.

```powershell
python kernel-edl/prepare_test.py ../kernel-v3/v3.2/nonroot/r93 test27 --base r93 --family nonroot --build 27 --version '#27 SMP PREEMPT Fri Dec 18 22:21:55 +0900 2026'
```

생성된 test27/index.txt의 대상과 해시를 검토한 후 기존 커널 목록 서명 절차로 test27/kernel_manifest.kmi를 생성합니다. 프로젝트의 서명 담당 환경에서는 기존 ../r10-qa07/sign.ps1에 test27의 절대 경로를 전달합니다. 키와 서명기는 배포본에 포함하지 않습니다. 그 다음 아래 명령으로 변환합니다.

```powershell
python kernel-edl/build.py test27/kernel_manifest.kmi flash-test27 --family nonroot --build 27 --kota test27/TB371FC-nonroot.kota
```

flash-test27 폴더를 Flash에 지정합니다. 공개 업로드는 필요 없습니다. 기존 서명키, KOTA3 형식, 지원 기반(r5/r43/r7/r93), boot_a 및 vbmeta_a 배치를 유지하면 이후 빌드도 같은 방식으로 추가할 수 있습니다.



[EDL 릴리즈](https://github.com/arkinu19/TB371FC-OneUI9/releases/tag/kernel-edl-2) · [원본 Kernel OTA 2](https://github.com/arkinu19/TB371FC-OneUI9-OTA/releases/tag/kernel-ota-2)

| Flash 표시 | 입력 패키지 |
| --- | --- |
| R9.3 커널 패치 · OneUI9-Original #1 | TB371FC-stock.kota |
| R9.3 커널 패치 · OneUI9-KSU-Original #13 | TB371FC-ksu.kota |
| R10 커널 패치 · OneUI9-Optimized #18 | TB371FC-nonroot.kota |
| R10 커널 패치 · OneUI9-KSU-Optimized #17 | TB371FC-ksunext.kota |

중요한 데이터를 백업하고 진행 중인 OTA 작업을 마치세요. Android 부팅 후 USB 디버깅을 승인한 TB371FC 한 대만 연결합니다. Flash 탭에서 **GitHub Releases**를 선택하고 커널 이름을 확인한 뒤 다운로드와 검증을 진행하세요. EDL 전송은 별도 확인이 필요합니다. 전송 중 연결을 유지하세요. 실기기 EDL 전송 및 부팅은 이 버전의 PC 시험 범위에 포함되지 않았습니다.

## 테스트 커널에서 정식 커널로 복구 · v1.4.2

1. 진행 중인 OTA를 마치고 데이터를 백업하세요. 다른 Android 기기와 9008 장치를 분리하고 대상 TB371FC 한 대만 연결하세요.
2. Flash → 커널 설치 → GitHub Releases에서 해당 롬과 호환되는 정식 커널 EDL 패키지를 선택하세요. 기존 커널의 해시나 등록 여부는 확인하지 않습니다. 설치할 패키지의 서명, 이미지 해시와 파티션 기록 범위는 검증합니다.
3. 지원 기반이 하나면 자동으로 선택됩니다. 여러 개면 실제 전체 설치 이력에 맞는 기반을 직접 선택해야 합니다. OTA 후 표시된 롬 버전만으로는 기반을 판단할 수 없습니다. 잘못 선택하면 부팅되지 않을 수 있으므로 확실하지 않으면 중단하세요.
4. Android에서 시작할 때는 USB 디버깅을 승인하세요. 기종과 보드, 활성 A 슬롯, 부트로더 잠금, 부팅 완료 및 전원 상태를 확인합니다. 이미 9008에 연결됐다면 기종과 활성 슬롯을 자동 확인할 수 없습니다. TB371FC와 A 슬롯을 직접 확인하고 동의 후 해당 COM 포트를 승인하세요. 선택한 기반의 boot_a와 vbmeta_a를 기록하는 동안 케이블을 분리하지 마세요.

기존 순정 커널 복원 메뉴(stock_kernel)는 ADB 승인 후에만 사용할 수 있습니다. 여러 기반이 있으면 직접 선택하세요.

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

To restore an official kernel after testing, choose a compatible signed kernel EDL package. Flash checks the target signature, image hashes and partition layout. It does not check the installed kernel hash or require prior registration. A single base is selected automatically. For multiple bases, select the original installation base yourself. Stop if unsure. A wrong base can prevent booting.

Finish pending updates, back up your data and disconnect all other devices. Android requires authorized USB debugging, a locked bootloader and active slot A. In 9008 mode, confirm the TB371FC model, active slot A and COM port yourself. The legacy stock kernel restore option requires authorized ADB.
