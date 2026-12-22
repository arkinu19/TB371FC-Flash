[한국어](../README.md) · **[English](README.en.md)** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [Tiếng Việt](README.vi.md) · [Русский](README.ru.md)

# TB371FC Flash

TB371FC Flash is a Windows x64 firmware flasher built with Rust and egui for the **Lenovo TB371FC**.

[Download the Windows ZIP](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [Release and SHA-256 checksums](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [Firmware repository](https://github.com/arkinu19/TB371FC-OneUI9)

> **Back up your data before flashing.** A full installation, restoring stock firmware, or changing the bootloader lock state can erase your data. Manual 9008 mode cannot identify the model. Disconnect other Android devices and verify that the tablet is a TB371FC.

Choose a compatible [signed kernel package](../kernel-edl/README.md). The installed kernel need not be registered. A single base is selected automatically. If several are available, choose the original installation base. Stop if unsure. In 9008 mode disconnect other devices and confirm TB371FC, active slot A and the COM port yourself.

![Preview of the Flash tab](flash.en.png)

## Getting started

1. Download **TB371FC-Flash-Windows-x64.zip** from the [latest release](https://github.com/arkinu19/TB371FC-Flash/releases/latest). Extract the entire archive into a new folder where you have write access.
2. Keep the `tools` and `driver` folders beside `TB371FC-Flash.exe` and run the executable. If the 9008 driver is missing, click the install button at the top and approve the Windows administrator prompt.
3. Open the **Flash** tab. Check that the package matches your tablet and that you meet its installation requirements. You can download the files and verify their SHA-256 checksums before flashing. If GitHub does not have the files, provide the matching local ZIP or all parts of the split archive.
4. Review the instructions and the risk of data loss, then type `TB371FC` to confirm. Use the same USB port when switching from ADB to EDL. In manual 9008 mode, confirm the detected COM port within 30 seconds.
5. Keep USB connected and leave the app running while it writes to the tablet. After the transfer, check that the tablet boots. If the result is unclear, review `flash-*.log` in the download folder before trying again.

### Connection and transfer

| Stage | What the app does |
| --- | --- |
| ADB, Fastboot, 9008 | Checks the connection about once a second. Polling pauses while the bootloader lock state changes. |
| ADB to EDL | Allows a different USB location after switching. Requires a single 9008 device and rechecks it before transfer. |
| 9008 connection | No automatic timeout. Confirm the port again if connected after 90 seconds. |
| Sahara loader transfer | You can stop the PC check, connection wait, loader transfer or pre-write read in the log panel. EDL mode may remain active. |
| Partition writing | Warns after 60 seconds without progress, then every 30 seconds. The app does not force the write to stop. |
| Finish | Marks slot A as booted successfully before the restart and verifies it, so the bootloader does not disable the slot after seven starts. Skipped with a notice if slot B is active or the partition table is not the expected one. |

If another 9008 device appears first during the switch, the app may select it. Keep only the target tablet connected throughout. Legacy stock kernel recovery requires authorized ADB. Before relocking the bootloader, verify that the installed firmware can boot with the bootloader locked.

## Firmware and source code

This repository hosts the flasher source and Windows releases. At startup and every 90 seconds, the app checks the [firmware catalog](https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher) and public releases in the firmware repository, excluding prereleases. The source tree excludes ROM images, device-specific `sn.img` files, user settings, and logs.

### Build on Windows

Use Windows x64 with the Rust MSVC toolchain, MSVC C++ Build Tools, and the Windows SDK. We tested v1.2.0 with Rust 1.100.1.

```powershell
git clone https://github.com/arkinu19/TB371FC-Flash.git
Set-Location TB371FC-Flash
cargo test --locked
cargo build --release --locked
.\target\release\TB371FC-Flash.exe --ui-smoke
```

`--ui-smoke` opens and closes the interface without sending commands to the device. To use your build, copy the `tools` and `driver` folders from the **matching version** of the Windows ZIP into the folder containing your EXE. The app checks the hashes of the flashing tools and loader. It ignores Windows executables in firmware ZIPs.

The default tests run without ROM files. Tests that require firmware archives, successful transfer logs, USB devices, or the Windows driver state are optional. See [Verification and bundled files](verification.en.md).
