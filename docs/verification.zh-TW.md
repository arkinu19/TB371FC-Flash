[한국어](verification.md) · [English](verification.en.md) · [日本語](verification.ja.md) · [简体中文](verification.zh-CN.md) · **[繁體中文](verification.zh-TW.md)** · [Tiếng Việt](verification.vi.md) · [Русский](verification.ru.md)

# v1.2.0 驗證方式

[← 返回使用說明](README.zh-TW.md)

## 發行檔案

從 [v1.2.0 發行頁面](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0)下載 Windows ZIP 和 `SHA256SUMS.txt`，並在下載資料夾中執行以下命令。請確認輸出的 SHA-256 值與清單中的 Windows ZIP 雜湊值一致。

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Windows ZIP 內的 `TB371FC-Flash` 資料夾包含執行檔、[使用指南](../README.txt)及下列執行階段檔案。各執行階段檔案的 SHA-256 值可在 [runtime.sha256](runtime.sha256) 中查閱。

| 類別 | 檔案 |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| EDL 傳輸工具與載入程式 | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Windows 執行階段 | `libwinpthread-1.dll` |
| Qualcomm USB 驅動程式 | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

上述檔案是 Rust 建置程序之外的外部元件。此儲存庫未提供這些檔案的原始碼或個別授權條款。Rust 相依套件及版本記錄在 [Cargo.lock](../Cargo.lock) 中。

## 選用檢查

預設執行的 `cargo test --locked` 包含 65 項檢查。其餘 7 項檢查僅在備妥所需環境後個別執行。請將以下範例中的資料夾換成實際存放所需資料的路徑。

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

- 韌體檢查會確認[測試清單](../src/catalog_test_fixture.json)所列的原始 ZIP 是否包含 XML 和其中參照的檔案。應用程式使用的即時清單會另行查詢。
- 記錄檔檢查所使用的資料夾須只放入已確認傳輸成功的 `flash-*.log` 檔案。
- Windows 裝置檢查會讀取目前電腦的 9008 裝置及驅動程式狀態。

執行另外兩項檢查前，請將發行套件的 `tools` 資料夾複製到**測試執行檔所在的資料夾**。請從 `cargo test --locked --no-run` 的輸出中確認測試 EXE 路徑。請勿在該資料夾混入其他裝置的工具。

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

執行 USB 位置檢查時，請在已安裝驅動程式的電腦上連接一部已授權 ADB 的 TB371FC。檢查會比對兩次讀取的 USB 位置，不會重新啟動或刷寫裝置。請勿將使用者記錄檔、裝置識別碼或個人檔案附加到議題或提交中。
