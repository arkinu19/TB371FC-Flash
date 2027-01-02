[한국어](../README.md) · **[English](README.en.md)** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [Tiếng Việt](README.vi.md) · [Русский](README.ru.md)

# TB371FC Flash

TB371FC Flash is a Windows x64 firmware flasher built with Rust and egui for the **Lenovo TB371FC**.

[Download the Windows ZIP](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [Release and SHA-256 checksums](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [Firmware repository](https://github.com/arkinu19/TB371FC-OneUI9)

> **Back up your data before flashing.** A full installation, restoring stock firmware, or changing the bootloader lock state can erase your data. Manual 9008 mode cannot identify the model. Disconnect other Android devices and verify that the tablet is a TB371FC.

Choose a compatible [signed kernel package](../kernel-edl/README.md). The installed kernel need not be registered. A single base is selected automatically. If several are available, choose the original installation base. Stop if unsure. In 9008 mode disconnect other devices and confirm TB371FC, active slot A and the COM port yourself.

## v2.1.4 · Restore 9008 reset retry on first-response timeout

Fixed an issue where the single 9008 state reset (`-k`) retry was skipped when waiting for the initial Sahara response (`SAHARA_WAIT_HELLO`) timed out after 30 seconds with no bytes received. Flash now verifies the connected device and attempts one 9008 reset only when the initial wait ends cleanly with zero bytes received. Timeouts after receiving any data or during reset still stop immediately without retrying.

## v2.1.3 · Package lists behind a proxy

If Flash cannot reach `raw.githubusercontent.com`, it requests the same catalog once through the GitHub API. Certificate and package checks stay in place. If both requests fail, Flash keeps the last list loaded in this session. Check the on-screen message and activity log for details. After an API retry, automatic refresh waits five minutes. You can still refresh manually at any time.

## v2.1.2 · Bootloader relock

Standalone relocking now follows the R5 script without checking the Fastboot product name or requiring an earlier ADB session. Connect only one TB371FC throughout. If already locked, the tablet is asked to reboot. Otherwise an empty `partition-size:proinfo` result stops relocking. Flash does not create the partition or change the GPT.

## v2.1.1 · Bootloader relock

Relocking switches from fastbootd to bootloader Fastboot automatically. A locked tablet simply reboots. For an unlocked tablet, Flash checks `proinfo` and sends the lock request once. **Confirming on the tablet erases your data.** Back up first and use only a ROM verified to boot when locked. Select `LOCK THE BOOTLOADER` with the volume buttons and press Power to confirm. If the reply is lost, check the tablet before retrying. Relocking remains separate from a full installation.

## v2.1.0 · Sahara / Firehose

If a Firehose XML response is received during the Sahara connection, the transfer is aborted. Hold down the power button to exit 9008 mode, then re-enter it. The initial response timeout is 30 seconds, the post-reset response timeout is 20 seconds, and the loader transfer is limited to a maximum of 120 seconds per attempt. These limits do not apply to partition writing.

## v2.0.8 · R14.1 · EDL

For a TB371FC **already running R14.1 (v38)** that stopped booting after V3, open **Change the kernel** in Flash 2.0.8 or later. Choose NonRoot V9 #101 or KernelSU-Next V9 #102, verify the download and connect one tablet in Qualcomm 9008 mode. No Android boot or USB debugging approval is needed. Confirm the installed ROM and slot A yourself. Flash checks the underlying system and stops before writing if no signed chain matches. Do not select a full install or factory reset. PC checks only. Recovery on hardware is untested.

## New in v2.0.7: storage size after a full installation, new warnings

- Fixed storage that could show up smaller than it is (64GB, for example) after a full installation. The data area is now created again at the tablet's full size on the first start. Installations that keep your data are unchanged. This was tested on a PC only, not yet on a real tablet. If the size is still too small, do a factory reset in recovery.
- The full backup screens now warn you to remove the device lock before backing up, and recommend a separate backup.
- Before a full installation you must agree to a disclaimer that the tablet can be bricked.

## New in v2.0.6: 9008 output in the activity log

- The whole output of the 9008 transfer tools (QSaharaServer and fh_loader) now also appears in the app's activity log and is included when you copy the log. In 2.0.5 it was only kept in the diagnostic log file.
- QSaharaServer now prints each step of the connection in more detail.
- If the tablet does not answer at all, its 9008 state is reset and the connection is tried once more. Some devices do not support the reset.

## New in v2.0.5: full output of the 9008 tools in the log

- The whole output of the 9008 transfer tools (QSaharaServer and fh_loader) is now kept in the diagnostic log, whether the transfer succeeds, fails, is cancelled or the tool cannot start.
- Folder paths, serial numbers, and user and PC names are hidden. Error codes, ports and file names stay readable.

## New in v2.0.4: error details and easier updates

- If a transfer tool fails, its error message is now kept in the diagnostic log. Paths, serial numbers and user names are hidden.
- Updates are applied even if other Flash windows are open. A window on the first screen opens again with the new version.
- You are asked to wait only while another window is busy with a job such as an installation or a backup.

## New in v2.0.3: checking the 9008 driver

- If only the setup information (INF) is left and the driver file is missing, the app now says that the driver has to be installed.
- Selecting "9008 driver installed" opens Settings, where the driver can be installed again at any time.
- The status changes right after the driver is added or removed.

## New in v2.0.2: kernels on unlocked tablets

- Kernels can now be installed on a tablet with an unlocked bootloader, as long as system verification (AVB) is on. This has not been confirmed on a real unlocked tablet yet, so back up first.
- The app does not install a kernel when system verification is off. The new kernel would turn verification on again, and the tablet might not start.
- If a requirement is not met, the app shows the reason and saves the lock and verification state in the diagnostic log.

## New in v2.0.1: forced update list

- Forced updates now come from the GitHub list, so a new one shows up without updating Flash.
- Before writing, the app checks the image hashes, the partition layout and that the kernel and boot images belong together. If anything does not fit, it stops before the tablet is written. The places and sizes to write are fixed in the app.
- Without an internet connection, only the R12 078 and R12.2 packages already on your PC are listed.

## New in v2.0: guided screens and full device backup

- Choose a task on the first screen. The app then walks you through the download, the connection, the final checks and the installation. Pictures show how to connect in 9008 mode.
- **Full device backup and restore** saves the entire storage to your PC as a sector-by-sector image, including the system, apps, settings and accounts. Empty space is left out, so the PC needs about the size of your user data plus 10-20 GiB, and at least 24 GiB free to start. Leftovers of deleted data can make it larger. On exFAT or FAT32 drives, or when you copy the folder elsewhere, it can take the full size (about 119 GiB for the 128 GB model).
- **One UI backup → One UI reinstall → One UI restore was confirmed on a real tablet.** You may have to sign in to your Samsung or Google account again after a restore. If you back up while the device is locked, the lock may not open after a restore. Remove the device lock before you back up. There was a report that a restore after ZUI -> OneUI9 -> ZUI worked, but the lock could not be opened. For now, don't trust the backup of this tool. A separate backup is recommended. A backup can only be restored to the tablet it came from. If you factory reset the tablet, update the system or change the bootloader lock after the backup, the data may not open and a reset may be needed.
- The backup folder contains your personal data, so keep it somewhere safe. Restoring never writes to device identity, security key, lock state, boot firmware or partition table areas.
- Before a restore the app compares the serial number stored in the tablet with the backup, and stops if it differs or can't be read. If a package would write to areas with security keys or device identity, such as `persist`, the app stops before anything is written.
- The 9008 driver button at the top shows whether the driver is installed and can install it. The USB speed of the connected tablet is shown as well.
- Packages with no file on GitHub or on your PC are no longer listed. Kernel Maker is not part of the Windows ZIP from 2.0 on.

![First screen](flash.en.png)

## Getting started

1. Download **TB371FC-Flash-Windows-x64.zip** from the [latest release](https://github.com/arkinu19/TB371FC-Flash/releases/latest). Extract the entire archive into a new folder where you have write access.
2. Keep the `profiles`, `tools` and `driver` folders beside `TB371FC-Flash.exe` and run the executable. If the 9008 driver is missing, install it from the connection step or **Settings** and approve the Windows administrator prompt.
3. Choose a task on the first screen and pick the package that matches your tablet. You can download the files and verify their SHA-256 checksums before connecting the tablet. If GitHub does not have the files, provide the matching local ZIP or all parts of the split archive.
4. Connect the tablet and tick every confirmation to enable the start button. To connect in 9008 mode by hand, follow the pictures and confirm that the detected COM port is your tablet.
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
