# TB371FC Flash v2.1.4 등록 안내

## ROM 조건이 있는 커널의 9008 복구

Flash 2.0.8부터 앱을 새로 빌드하지 않고 GitHub 정식 릴리스로 등록할 수 있습니다. KOTA3 서명 목록에서 최소 ROM 값이 있는 항목은 커널 OTA만으로는 9008 복구용으로 표시되지 않습니다. 최소 ROM을 0으로 변경하지 마세요. 검증한 시스템 조합을 지정해 별도 EDL 패키지를 만드세요.

1. 공식 KOTA 파일을 `kota` 폴더에 모읍니다. 원래 서명된 13열 `kernel_manifest.kmi`와 대상 시스템별 AVB 검증 결과가 필요합니다.
2. 아래 예시처럼 `plan.json`을 작성합니다. `chains`는 설치 기반별로 대상 커널의 vbmeta와 **기존 시스템의 vbmeta_system**을 조합한 부팅 지문입니다. 부팅 이미지 SHA-256과 다릅니다. 서명 목록에 같은 빌드·이미지·정책으로 등록된 별칭 행이어야 합니다. `targets`에 각 종류를 하나씩 추가할 수 있습니다.

```json
{
  "rom": "R14.1",
  "display_version": 9,
  "targets": [
    {
      "variant": "nonroot",
      "build": 101,
      "chains": {
        "r93": "0aca824fb3caec5010d4e0a90819b5854e131039428c5331167fde39750701b1",
        "r113": "224a9cd325b6b9586c03073f80c77771d8d1fc09ab7b4a32ee392383b2876973"
      }
    }
  ]
}
```

3. `python -B kernel-edl/recovery.py kota kernel_manifest.kmi plan.json release-kernel`을 실행하세요. Python 3.10 이상과 cryptography가 필요합니다. JSON의 `edl_recovery.min_rom`은 서명 목록에서 읽습니다. 표시할 ROM 이름과 실제 OTA 버전 코드가 같은 릴리스인지 확인하세요.
4. 아래 검증과 게시 절차를 따르세요. Flash는 설치 시 9008에서 실제 vbmeta_a의 기반과 vbmeta_system_a를 대조합니다. 하나의 서명된 조합만 일치해야 기록합니다. Android 연결 시에는 현재 OTA 정보도 대조합니다. 9008 직결 시에는 사용자가 설치했던 ROM과 A 슬롯을 확인해야 합니다.

## 강제 업데이트

2.0.1부터 GitHub 릴리스에 올린 강제 업데이트가 Flash 업데이트 없이 목록에 표시됩니다. 2.0.0 이하는 R12 078 + #49와 R12.2 + #60만 표시합니다.

```powershell
python -X utf8 register_rom.py .\TB371FC_R13_Force70.zip .\release-force --title "R13 + #70 · Nonroot"
```

- ZIP의 최상위 폴더는 `tb371fc-force49`이고, `image` 폴더에 이미지 14개와 `rawprogram_force49.xml`이 있어야 합니다. 이 이름은 형식 이름이라 커널 번호와 상관없이 그대로 씁니다. 등록 도구가 이 폴더 이름을 보고 강제 업데이트로 처리합니다.
- 이미지 14개의 크기와 쓰는 위치는 R12.2와 같아야 합니다. 앱에 고정된 값이라 다르면 등록 도구와 앱이 모두 거절합니다.
- 등록 도구가 `images`(이미지별 SHA-256)와 `vbmeta_digest`(정상 부팅 때 `ro.boot.vbmeta.digest` 값)를 ZIP에서 계산해 `tb371fc-flash-v1.json`에 넣습니다. 직접 적을 필요가 없습니다.
- 앱은 쓰기 전에 `super_qfil_1.img`의 파티션 구성을 확인하고, `boot`·`dtbo`·`recovery`·`vbmeta_system`이 `vbmeta.img`와 맞는지 대조합니다.
- 목록에서는 파일 이름의 `R13` 같은 버전으로 최신순 정렬합니다. 언어별 이름은 `titles`에 ko, en, ja, zh-CN, zh-TW, vi, ru로 추가할 수 있습니다.
- 화면에서 비루팅 커널로 바뀐다고 안내하므로 비루팅 패키지만 등록하세요.
- 원본 파티션은 자동 백업되지 않습니다. 일부 버전에서만 검증되었습니다. 원칙적으로 데이터는 삭제되지 않지만 검증하지 않은 기기는 초기화가 필요할 수도 있습니다.

## v1.4.3 커널 버전과 설치 기반

- 커널 설치에서 Original과 KSU를 구분합니다. 지원하는 서명된 EDL과 공개 커널 OTA를 함께 조회합니다. 설치할 때는 서명 목록에 지정된 파일과 크기, 해시를 확인하고 TB371FC용 XML로 boot_a와 vbmeta_a만 준비합니다.
- 표시 버전은 패키지의 display_version 양의 정수 또는 GitHub 제목의 Optimized vN에서 읽습니다. 첫 공개판에 버전이 없고 다음 공개판이 V2인 경우에만 첫 버전을 V1으로 표시합니다. 정식 이미지와 일치하는 로컬 테스트 패키지는 같은 표시 버전을 쓸 수 있습니다. 빌드 번호로 버전을 추정하지 않습니다.
- Kernel Maker(2.0부터 Windows ZIP 미포함, 소스는 kernel-edl)는 receipt.json의 display_version을 우선하고, 없으면 가까운 vN.x 또는 kernel-vN 폴더에서 읽습니다. 제작 스크립트는 --display-version N도 지원합니다. 버전과 설치 가능 여부는 별개입니다. 통합 시스템·vendor 시험본을 커널 단독으로 사용하지 마세요.
- Android USB 디버깅이 승인된 기기는 확인 창에서 vendor 크기를 읽어 기반 후보를 보여줍니다. 같은 크기의 기종별 구성은 구분할 수 없습니다. 실제 설치 이력에 맞게 선택하세요. 9008 모드에서는 자동 감지가 불가능합니다.
- OTA 저장소의 TB371FC_OneUI<버전>_R<버전>_EDL_Delta_Updater.zip은 단일 ZIP 기준으로 파일명과 내부 폴더명이 일치해야 하며, bases_manifest.json과 해당 XML이 필요합니다. 일반 Android OTA ZIP은 표시하지 않습니다. 보조 저장소는 자동 갱신 시 10분간 캐시합니다. 새로고침 버튼은 다시 조회합니다.


[펌웨어 저장소](https://github.com/arkinu19/TB371FC-OneUI9/releases)에 **공개 정식 릴리스**를 만듭니다. 한 릴리스에 tb371fc-flash-v1.json 하나와 그 안에 나열된 파일을 함께 올립니다. 초안과 프리릴리스는 표시되지 않습니다. 태그와 표시 제목에 특정 버전 번호를 넣을 필요가 없습니다.

| 화면 | kind | 필요한 내용 |
|---|---|---|
| 시스템 재설치 | edl_full | image 폴더에 rawprogram0~5.xml 및 patch0~5.xml. 데이터 삭제 가능 |
| 업데이트 EDL 플래싱 | edl_delta | image/bases_manifest.json 및 기반별 이미지와 XML. vbmeta_system 해시로 적용 경로 선택 |
| 업데이트 EDL 플래싱 | edl_update | 지정한 rawprogram XML 한 개와 필요한 경우 patch4.xml |
| 강제 업데이트 | edl_force49 | tb371fc-force49/image 폴더에 이미지 14개. images와 vbmeta_digest 필요 |
| 커널 설치 | kernel_edl | 서명된 KMI와 일치하는 KOTA에서 만든 EDL 패키지 |

## 등록 파일 만들기

소스 ZIP을 풀고 프로젝트 폴더에서 실행합니다. 출력은 매번 새 폴더를 사용하세요.

```powershell
python -X utf8 register_rom.py .\full.zip .\release-full --title "One UI 전체 설치"
python -X utf8 register_rom.py .\delta.zip .\release-delta --title "One UI EDL 델타"
python -X utf8 register_rom.py .\update.zip .\release-update --title "One UI EDL 업데이트" --program rawprogram_update.xml
python -B kernel-edl/build.py .\kota .\release-kernel --index .\signed.kmi
```

- ROM은 영문 파일명과 단일 최상위 폴더를 사용합니다. 전체 설치에서 기기 제작 절차가 UFS 부트 LUN 1 지정을 요구할 때만 --boot-lun-one을 추가합니다. 단일 업데이트에 patch4.xml 적용이 필요한 경우에만 --patch4를 추가합니다.
- 커널은 기존 신뢰 키로 서명한 최신 색인을 사용하세요. 복구할 정식 커널의 지원 기반을 명시하세요. v1.4.2에서는 설치된 커널을 등록하지 않아도 됩니다. 단일 기반은 자동 선택되고 복수 기반은 사용자가 직접 선택합니다.
- 기존 릴리스와 중복되지 않는 파일명을 사용하세요. 기존 형식의 부트 LUN과 순정 복구 정보는 각각 profiles/legacy-boot-lun.json과 profiles/legacy-stock-restore.json에 남아 있습니다.

## 검증과 게시

전체 설치 검증에는 실행 파일 옆에 배포본의 tools와 profiles 폴더가 필요합니다. Windows 배포본의 실행 파일로 각 폴더를 확인하세요. 아래 예시는 PowerShell에서 공백 없는 경로를 사용합니다.

```powershell
Start-Process .\TB371FC-Flash.exe -ArgumentList '--check-manifest=C:\release-delta\tb371fc-flash-v1.json' -Wait -PassThru
```

종료 코드 0과 해당 폴더의 flash-check.json을 확인합니다. PC에서 파일 준비와 검증만 수행합니다. 부팅 가능 여부는 별도 실기기 검증이 필요합니다.

릴리스 첨부 파일은 생성한 JSON과 원본 ZIP 또는 모든 분할 파일(.zip.001부터)입니다. 검증 중 생성된 병합본, prepared 폴더, 검사 결과와 서명용 개인 키는 제외하세요. 게시 후 Flash에서 해당 카테고리를 새로고침합니다. 앱 실행 시와 이후 90초마다 목록을 갱신합니다.

일반 Android OTA ZIP만 올리면 표시되지 않습니다. 새로운 기종, 파티션 구성, 서명 방식 또는 다른 설치 절차가 필요하면 툴 지원을 추가해야 합니다.

## Flash 앱 업데이트 게시

1.7.0부터 앱이 TB371FC-Flash 저장소의 최신 정식 릴리스를 읽어 스스로 업데이트합니다. 정식 릴리스로 게시하면 모든 사용자에게 바로 배포됩니다.

- 태그는 v1.7.1처럼 숫자 세 자리이며 Cargo.toml의 버전과 같아야 합니다. 다르면 설치하지 않습니다.
- 첨부 파일 이름은 TB371FC-Flash-Windows-x64.zip, ZIP 안의 최상위 폴더는 TB371FC-Flash로 유지하세요.
- 최상위에는 exe, txt, md 파일만, 폴더는 tools, driver, profiles만 넣을 수 있습니다. 다른 경로가 있으면 전체를 거부합니다.
- flash-update.json을 함께 올리세요. 앱은 이 파일의 version, size, sha256만 보고 새 버전을 판단합니다. 없으면 업데이트 안내가 나오지 않습니다.
- 초안과 사전 릴리스는 배포되지 않습니다. 파일을 모두 올린 뒤 정식으로 전환하세요.
