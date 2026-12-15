**[한국어](verification.md)** · [English](verification.en.md) · [日本語](verification.ja.md) · [简体中文](verification.zh-CN.md) · [繁體中文](verification.zh-TW.md) · [Tiếng Việt](verification.vi.md) · [Русский](verification.ru.md)

# v1.2.0 검증 방법

[← 사용 안내로 돌아가기](../README.md)

## 배포 파일

[v1.2.0 릴리스](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0)에서 Windows ZIP과 `SHA256SUMS.txt`를 내려받고, 다운로드 폴더에서 다음 명령을 실행합니다. 출력된 SHA-256 값이 목록의 Windows ZIP 해시와 일치하는지 확인하세요.

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Windows ZIP의 `TB371FC-Flash` 폴더에는 실행 파일과 [사용 안내서](../README.txt), 아래의 런타임 파일이 들어 있습니다. 각 런타임 파일의 SHA-256은 [runtime.sha256](runtime.sha256)에서 확인할 수 있습니다.

| 구분 | 파일 |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| EDL 전송 도구와 로더 | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Windows 런타임 | `libwinpthread-1.dll` |
| Qualcomm USB 드라이버 | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

위 파일들은 Rust 빌드가 생성하는 파일과 별개인 외부 구성 요소입니다. 이 저장소는 해당 파일의 소스나 개별 라이선스를 제공하지 않습니다. Rust 의존성 및 버전은 [Cargo.lock](../Cargo.lock)에 기록합니다.

## 선택 검사

기본 `cargo test --locked`에는 65개 검사가 포함되어 있습니다. 추가 검사 7개는 필요한 환경이 준비된 경우에만 개별로 실행하세요. 아래 예시의 폴더는 실제 자료를 보관한 경로로 바꾸세요.

```powershell
$env:TB371FC_QA_FIRMWARE = 'D:\Firmware'
cargo test --locked check_xml_and_payloads -- --ignored
cargo test --locked prepare_r5_offline -- --ignored

$env:TB371FC_KERNEL_PARTS = 'D:\KernelEDL2'
cargo test --locked prepare_four_kernel_archives -- --ignored

$env:TB371FC_QA_SUCCESS_LOGS = 'D:\SuccessfulTransfers'
cargo test --locked replay_local_finished_logs_if_supplied -- --ignored

cargo test --locked windows_probe -- --ignored
```

- 펌웨어 검사는 [테스트용 목록](../src/catalog_test_fixture.json)에 있는 원본 ZIP에서 XML과 참조 파일의 존재를 확인합니다. 앱의 실시간 목록은 별도로 조회합니다.
- 로그 검사는 성공이 확인된 전송의 `flash-*.log` 파일만 넣은 폴더를 사용하세요.
- Windows 장치 검사는 현재 PC의 9008 장치 및 드라이버 상태를 읽습니다.

나머지 두 검사는 배포본의 `tools` 폴더를 **테스트 실행 파일 옆**에 복사한 뒤 실행합니다. `cargo test --locked --no-run` 출력에서 테스트 EXE 경로를 확인하세요. 해당 폴더에 다른 기기의 도구를 섞지 마세요.

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

USB 위치 검사는 드라이버가 설치된 PC에 ADB를 승인한 TB371FC 한 대를 연결한 상태에서 수행합니다. 두 번 읽은 USB 위치를 대조하며 재부팅이나 플래싱은 하지 않습니다. 사용자 로그, 기기 식별자, 개인용 파일은 이슈나 커밋에 첨부하지 마세요.
