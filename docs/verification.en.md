[한국어](verification.md) · **[English](verification.en.md)** · [日本語](verification.ja.md) · [简体中文](verification.zh-CN.md) · [繁體中文](verification.zh-TW.md) · [Tiếng Việt](verification.vi.md) · [Русский](verification.ru.md)

# Verifying v1.2.0

[← Back to the user guide](README.en.md)

## Release files

Download the Windows ZIP and `SHA256SUMS.txt` from the [v1.2.0 release](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0). Run these commands in the download folder. Compare the calculated SHA-256 value with the entry for the Windows ZIP.

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The `TB371FC-Flash` folder in the Windows ZIP contains the executable, the [quick start guide](../README.txt), and the runtime files below. See [runtime.sha256](runtime.sha256) for individual file checksums.

| Component | Files |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| EDL transfer tools and loader | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Windows runtime | `libwinpthread-1.dll` |
| Qualcomm USB driver | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

These external components ship separately from the Rust build output. This repository does not include their source code or individual licenses. [Cargo.lock](../Cargo.lock) lists the Rust dependencies and their versions.

## Optional tests

`cargo test --locked` runs 65 tests by default. Run each of the 7 additional tests only when its prerequisites are available. Replace the sample paths with the folders containing your files.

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

- The firmware test checks that the original ZIPs listed in the [test catalog](../src/catalog_test_fixture.json) contain the expected XML files and the files they reference. The app fetches its live catalog separately.
- For the log test, use a folder containing only `flash-*.log` files from confirmed successful transfers.
- The Windows test reads the current 9008 device and driver status on this PC.

For the last two tests, run `cargo test --locked --no-run` to locate the test executable. Copy the release's `tools` folder **beside the test executable**. Keep tools for other devices out of that folder.

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

For the USB location test, install the driver and connect one TB371FC that has authorized ADB on this PC. The test compares two USB location readings without rebooting or flashing the tablet. Keep user logs, device identifiers, and private files out of issues and commits.
