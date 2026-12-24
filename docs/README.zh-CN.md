[한국어](../README.md) · [English](README.en.md) · [日本語](README.ja.md) · **[简体中文](README.zh-CN.md)** · [繁體中文](README.zh-TW.md) · [Tiếng Việt](README.vi.md) · [Русский](README.ru.md)

# TB371FC Flash

适用于联想 **TB371FC** 的 Windows x64 固件刷写工具，使用 Rust 和 egui 开发。

[下载 Windows ZIP](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [发布版本与 SHA-256](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [固件仓库](https://github.com/arkinu19/TB371FC-OneUI9)

> **安装前请备份数据。** 完整安装、恢复原厂固件以及更改引导加载程序的锁定状态均可能清除数据。在手动进入的 9008 模式下，工具无法自动识别设备型号。请断开其他 Android 设备，并确认目标设备为 TB371FC。

选择兼容的[已签名内核包](../kernel-edl/README.md)。无需登记当前内核。只有一个安装基底时自动选择，多个时请手动选择最初安装的基底。不确定时请停止。在 9008 模式下，请断开其他设备并自行确认 TB371FC、当前活动槽 A 和 COM 端口。

## v2.0 新功能：分步界面与整机备份

- 在首页选择要做的事，应用会依次引导下载、连接、确认和安装，并用图片说明 9008 连接方法。
- 新增**整机备份与恢复**。可将包含系统、应用、设置和账号的全部存储以扇区级镜像保存到电脑。保存时会跳过空白空间，电脑需要约为用户数据加 10–20 GiB，开始时至少要有 24 GiB 可用。如有已删除数据的残留，可能会更大。在 exFAT 或 FAT32 磁盘上，或将文件夹复制到别处时，可能会占用完整大小（128GB 机型约 119 GiB）。
- **One UI 备份 → 重装 One UI → 恢复 One UI 已在真实平板上确认。** 恢复后可能需要重新登录三星账号或 Google 账号。理论上也可以备份和恢复 ZUI，但尚未实际测试，请谨慎使用。 重要文件请另行复制。备份只能恢复到原来的那台平板。如果备份后恢复过出厂设置、更新过系统或更改过引导加载程序锁定状态，数据可能无法打开，需要重置。
- 备份文件夹含有个人信息，请妥善保管。恢复时不会写入设备唯一信息、安全密钥、锁定状态、启动固件和分区表。
- 恢复前会核对平板内部的序列号与备份是否一致，不一致或无法读取时会停止。如果安装包要写入 `persist` 等保存安全密钥或唯一信息的区域，会在写入前停止。
- 顶部的 9008 驱动按钮会显示驱动是否已安装，并可直接安装。同时显示已连接平板的 USB 速度。
- GitHub 和电脑上都没有文件的安装包不再显示在列表中。从 2.0 起，Windows ZIP 不再包含 Kernel Maker。

![首页](flash.zh-CN.png)

## 快速入门

1. 从[发布页面](https://github.com/arkinu19/TB371FC-Flash/releases/latest)下载 **TB371FC-Flash-Windows-x64.zip**，解压到一个有写入权限的新文件夹。
2. 将 `profiles`、`tools` 和 `driver` 文件夹保留在 `TB371FC-Flash.exe` 旁边并运行程序。如果缺少 9008 驱动，请在连接步骤或**设置**中安装，并同意 Windows 管理员权限请求。
3. 在首页选择要做的事，再选择适合平板的安装包。连接平板之前即可先下载并校验 SHA-256。如果 GitHub 上没有文件，需要提供匹配的本地 ZIP 或全部分卷。
4. 连接平板并勾选所有确认项后，开始按钮才会启用。手动进入 9008 时请按图操作，并确认检测到的 COM 端口就是目标平板。
5. 写入过程中请勿拔掉 USB 线或强制关闭应用。完成后检查平板能否启动。如果结果不明确，请先查看保存目录中的 `flash-*.log`，再决定是否重试。

### 连接与传输

| 阶段 | 行为 |
| --- | --- |
| ADB、Fastboot、9008 | 大约每 1 秒查询一次状态。更改锁定状态时暂停自动查询 |
| 从 ADB 切换到 EDL | 允许切换后 USB 位置改变。只接受一台 9008 设备，并在传输前再次确认。 |
| 9008 连接 | 不限时。等待 90 秒后连接时需再次确认端口。 |
| 传输 Sahara 加载程序 | 可在日志区停止电脑检查、等待连接、加载程序传输或写入前读取。设备可能仍处于 EDL 模式。 |
| 写入分区 | 进度连续 60 秒未增加时发出警告，之后每 30 秒提醒一次。应用不会自动强制终止写入 |
| 收尾 | 重启前为槽位 A 写入启动成功标记并验证，防止启动七次后槽位被禁用。如果槽位 B 处于活动状态或分区表与预期不符，则跳过并提示。 |

如果在同一个端口上换接另一台设备，工具无法区分。旧版原厂内核恢复功能需要授权 ADB。重新锁定引导加载程序之前，请确认已安装的固件可以在锁定状态下启动。

## 固件与源代码

此仓库维护刷写工具的源代码和 Windows 发布包。应用启动时及此后每隔 90 秒都会查询现有的[固件目录](https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher)和该仓库的常规发布版本。源代码不包含 ROM 镜像、个人专用的 `sn.img`、用户设置和日志。

### 在 Windows 上构建

需要 Windows x64、Rust MSVC 工具链、MSVC C++ 生成工具和 Windows SDK。v1.2.0 使用 Rust 1.100.1 在 Windows 上完成了验证。

```powershell
git clone https://github.com/arkinu19/TB371FC-Flash.git
Set-Location TB371FC-Flash
cargo test --locked
cargo build --release --locked
.\target\release\TB371FC-Flash.exe --ui-smoke
```

`--ui-smoke` 会打开并关闭界面，不会向设备发送命令。正常使用时，请从**相同版本**的 Windows ZIP 中复制 `tools` 和 `driver` 文件夹，放到构建出的 EXE 旁边。应用不会从固件 ZIP 中提取 Windows 可执行文件，并会校验刷写所用加载程序和工具的哈希值。

默认测试无需另行准备 ROM。需要实际固件 ZIP、成功传输日志、USB 设备或 Windows 驱动程序状态的检查可按需执行。请参阅[验证方法与所含文件](verification.zh-CN.md)。
