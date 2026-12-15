[한국어](verification.md) · [English](verification.en.md) · [日本語](verification.ja.md) · **[简体中文](verification.zh-CN.md)** · [繁體中文](verification.zh-TW.md) · [Tiếng Việt](verification.vi.md) · [Русский](verification.ru.md)

# v1.2.0 验证方法

[← 返回使用说明](README.zh-CN.md)

## 发布文件

从 [v1.2.0 发布页面](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0)下载 Windows ZIP 和 `SHA256SUMS.txt`，并在下载目录中运行以下命令。请确认输出的 SHA-256 值与列表中的 Windows ZIP 哈希值一致。

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Windows ZIP 的 `TB371FC-Flash` 文件夹包含可执行文件、[使用指南](../README.txt)以及下列运行时文件。各运行时文件的 SHA-256 值见 [runtime.sha256](runtime.sha256)。

| 类别 | 文件 |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| EDL 传输工具和加载程序 | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Windows 运行时 | `libwinpthread-1.dll` |
| Qualcomm USB 驱动程序 | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

上述文件是 Rust 构建之外的外部组件。此仓库未提供这些文件的源代码或各自的许可证。Rust 依赖项及其版本记录在 [Cargo.lock](../Cargo.lock) 中。

## 可选检查

默认运行的 `cargo test --locked` 包含 65 项检查。其余 7 项检查仅在准备好所需环境后单独运行。请将以下示例中的文件夹替换为实际存放所需文件的路径。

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

- 固件检查会确认[测试清单](../src/catalog_test_fixture.json)所列的原始 ZIP 中包含 XML 和所引用的文件。应用使用的实时清单会单独查询。
- 日志检查使用的文件夹中只能放已确认传输成功的 `flash-*.log` 文件。
- Windows 设备检查会读取当前电脑上的 9008 设备及其驱动程序状态。

运行另外两项检查之前，请将发布包中的 `tools` 文件夹复制到**测试可执行文件旁边**。请从 `cargo test --locked --no-run` 的输出中查找测试 EXE 路径。请勿在该文件夹中混入其他设备的工具。

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

执行 USB 位置检查时，请在已安装驱动程序的电脑上连接一台已授权 ADB 的 TB371FC。检查会比对两次读取的 USB 位置，不会重启或刷写设备。请勿将用户日志、设备标识符或个人文件附加到议题或提交中。
