[한국어](../README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · **[繁體中文](README.zh-TW.md)** · [Tiếng Việt](README.vi.md) · [Русский](README.ru.md)

# TB371FC Flash

適用於 Lenovo **TB371FC** 的 Windows x64 韌體刷寫工具，使用 Rust 和 egui 開發。

[下載 Windows ZIP](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [發行版本與 SHA-256](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [韌體儲存庫](https://github.com/arkinu19/TB371FC-OneUI9)

> **安裝前請備份資料。** 完整安裝、還原原廠韌體及變更開機載入程式的鎖定狀態，都可能清除資料。在手動進入的 9008 模式下，工具無法自動辨識裝置型號。請中斷其他 Android 裝置的連線，並確認目標裝置為 TB371FC。

選擇相容的[已簽署核心套件](../kernel-edl/README.md)。無須登錄目前的核心。只有一個安裝基底時會自動選取，多個時請手動選擇最初安裝的基底。不確定時請停止。在 9008 模式下，請拔除其他裝置並自行確認 TB371FC、作用中的插槽 A 和 COM 連接埠。

## v2.0 新功能：逐步引導畫面與整機備份

- 在首頁選擇要做的事，應用程式會依序引導下載、連接、確認和安裝，並以圖片說明 9008 連接方法。
- 新增**整機備份與還原**。可將包含系統、應用程式、設定和帳號的全部儲存空間以磁區級映像存到電腦。儲存時會略過空白空間，電腦需要約為使用者資料加 10–20 GiB，開始時至少要有 24 GiB 可用。若有已刪除資料的殘留，可能會更大。在 exFAT 或 FAT32 磁碟上，或將資料夾複製到別處時，可能會占用完整大小（128GB 機型約 119 GiB）。
- **One UI 備份 → 重新安裝 One UI → 還原 One UI 已在實際平板上確認。** 還原後可能需要重新登入三星帳號或 Google 帳號。理論上也可以備份和還原 ZUI，但尚未實際測試，請謹慎使用。 重要檔案請另外複製。備份只能還原到原本的那台平板。若備份後曾恢復原廠設定、更新系統或變更開機載入程式鎖定狀態，資料可能無法開啟而需要重設。
- 備份資料夾含有個人資訊，請妥善保管。還原時不會寫入裝置專屬資訊、安全金鑰、鎖定狀態、開機韌體和分割區表。
- 還原前會核對平板內部的序號與備份是否一致，不一致或無法讀取時會停止。如果套件要寫入 `persist` 等保存安全金鑰或唯一資訊的區域，會在寫入前停止。
- 頂端的 9008 驅動程式按鈕會顯示是否已安裝，並可直接安裝。同時顯示已連接平板的 USB 速度。
- GitHub 和電腦上都沒有檔案的套件不再顯示在清單中。從 2.0 起，Windows ZIP 不再包含 Kernel Maker。

![首頁](flash.zh-TW.png)

## 開始使用

1. 從[發行頁面](https://github.com/arkinu19/TB371FC-Flash/releases/latest)下載 **TB371FC-Flash-Windows-x64.zip**，解壓縮到可寫入的新資料夾。
2. 將 `profiles`、`tools` 和 `driver` 資料夾保留在 `TB371FC-Flash.exe` 旁邊並執行程式。若缺少 9008 驅動程式，請在連接步驟或**設定**中安裝，並同意 Windows 系統管理員權限要求。
3. 在首頁選擇要做的事，再選擇適合平板的套件。連接平板前即可先下載並驗證 SHA-256。若 GitHub 上沒有檔案，需要提供相符的本機 ZIP 或所有分割檔。
4. 連接平板並勾選所有確認項目後，開始按鈕才會啟用。手動進入 9008 時請依圖操作，並確認偵測到的 COM 連接埠就是目標平板。
5. 寫入期間請勿拔除 USB 線或強制關閉應用程式。完成後請確認平板能否開機。如果結果不明確，請先查看儲存資料夾中的 `flash-*.log`，再決定是否重試。

### 連線與傳輸

| 階段 | 行為 |
| --- | --- |
| ADB、Fastboot、9008 | 約每 1 秒查詢一次狀態。變更鎖定狀態時會暫停自動查詢 |
| 從 ADB 切換至 EDL | 允許切換後 USB 位置變更。僅接受一部 9008 裝置，並在傳輸前再次確認。 |
| 9008 連線 | 不限時。等待 90 秒後連線時須再次確認連接埠。 |
| 傳輸 Sahara 載入程式 | 可在記錄區停止電腦檢查、等待連線、載入程式傳輸或寫入前讀取。裝置可能仍處於 EDL 模式。 |
| 寫入分割區 | 進度連續 60 秒沒有提升時發出警告，之後每 30 秒提示一次。應用程式不會自動強制終止寫入 |
| 收尾 | 重新啟動前為插槽 A 寫入啟動成功標記並驗證，防止啟動七次後插槽被停用。如果插槽 B 處於使用中或分割表與預期不符，則略過並提示。 |

如果在同一個連接埠換接另一部裝置，工具無法辨識。舊版原廠核心還原功能需要授權 ADB。重新鎖定開機載入程式前，請確認目前安裝的韌體可以在鎖定狀態下開機。

## 韌體與原始碼

此儲存庫維護刷寫工具的原始碼和 Windows 發行套件。應用程式啟動時及之後每隔 90 秒會查詢既有的[韌體目錄](https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher)和該儲存庫的一般發行版本。原始碼不包含 ROM 映像、個人專用的 `sn.img`、使用者設定及記錄檔。

### 在 Windows 上建置

需要 Windows x64、Rust MSVC 工具鏈、MSVC C++ 建置工具和 Windows SDK。v1.2.0 使用 Rust 1.100.1 在 Windows 上完成驗證。

```powershell
git clone https://github.com/arkinu19/TB371FC-Flash.git
Set-Location TB371FC-Flash
cargo test --locked
cargo build --release --locked
.\target\release\TB371FC-Flash.exe --ui-smoke
```

`--ui-smoke` 會開啟並關閉介面，不會向裝置傳送命令。一般使用時，請從**相同版本**的 Windows ZIP 複製 `tools` 和 `driver` 資料夾，與建置出的 EXE 放在同一層。應用程式不會從韌體 ZIP 取出 Windows 執行檔，並會驗證刷寫所用載入程式和工具的雜湊值。

預設測試無須另外準備 ROM。需要實際韌體 ZIP、成功傳輸記錄檔、USB 裝置或 Windows 驅動程式狀態的檢查可視需要執行。請參閱[驗證方式與隨附檔案](verification.zh-TW.md)。
