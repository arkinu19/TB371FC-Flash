# TB371FC Flash v1.4.2 등록 안내

[펌웨어 저장소](https://github.com/arkinu19/TB371FC-OneUI9/releases)에 **공개 정식 릴리스**를 만듭니다. 한 릴리스에 tb371fc-flash-v1.json 하나와 그 안에 나열된 파일을 함께 올립니다. 초안과 프리릴리스는 표시되지 않습니다. 태그와 표시 제목에 특정 버전 번호를 넣을 필요가 없습니다.

| 화면 | kind | 필요한 내용 |
|---|---|---|
| 시스템 재설치 | edl_full | image 폴더에 rawprogram0~5.xml 및 patch0~5.xml. 데이터 삭제 가능 |
| 업데이트 EDL 플래싱 | edl_delta | image/bases_manifest.json 및 기반별 이미지와 XML. vbmeta_system 해시로 적용 경로 선택 |
| 업데이트 EDL 플래싱 | edl_update | 지정한 rawprogram XML 한 개와 필요한 경우 patch4.xml |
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
