[한국어](verification.md) · [English](verification.en.md) · **[日本語](verification.ja.md)** · [简体中文](verification.zh-CN.md) · [繁體中文](verification.zh-TW.md) · [Tiếng Việt](verification.vi.md) · [Русский](verification.ru.md)

# v1.2.0 の検証方法

[← 日本語の README に戻る](README.ja.md)

## 配布ファイル

[v1.2.0 リリース](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0)から Windows 版 ZIP と `SHA256SUMS.txt` をダウンロードし、ダウンロード先のフォルダーで以下のコマンドを実行します。表示された SHA-256 が、一覧に記載された Windows 版 ZIP のハッシュと一致することを確認してください。

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Windows 版 ZIP 内の `TB371FC-Flash` フォルダーには、実行ファイル、[使用ガイド](../README.txt)、以下のランタイムファイルが入っています。各ランタイムファイルの SHA-256 は [runtime.sha256](runtime.sha256) で確認できます。

| 種別 | ファイル |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| EDL 転送ツールとローダー | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Windows ランタイム | `libwinpthread-1.dll` |
| Qualcomm USB ドライバー | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

上記は外部コンポーネントで、Rust ビルドの生成物とは別です。このリポジトリでは、これらのファイルのソースコードや個別のライセンスを提供していません。Rust の依存関係とバージョンは [Cargo.lock](../Cargo.lock) に記録されています。

## 任意のテスト

標準の `cargo test --locked` には 65 件のテストが含まれます。追加の 7 件は、必要な環境が整っている場合に限り、個別に実行してください。以下の例のフォルダーは、実際のデータを保存したパスに置き換えてください。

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

- ファームウェアのテストは、[テスト用一覧](../src/catalog_test_fixture.json)に記載された元の ZIP 内に XML と参照先ファイルが存在することを確認します。アプリは最新の一覧を別途取得します。
- ログのテストには、転送の成功を確認した `flash-*.log` ファイルだけを含むフォルダーを使用してください。
- Windows デバイスのテストは、現在の PC の 9008 デバイスとドライバーの状態を読み取ります。

残りの 2 件は、配布版の `tools` フォルダーを**テスト用実行ファイルと同じ場所**にコピーしてから実行します。テスト用 EXE のパスは `cargo test --locked --no-run` の出力で確認してください。そのフォルダーに別の端末用のツールを混在させないでください。

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

USB 接続位置のテストは、ドライバーをインストールした PC に、ADB 接続を許可した TB371FC を 1 台だけつないで行います。USB の接続位置を 2 回読み取って照合します。再起動や書き込みは行いません。ユーザーログ、端末の識別子、個人用ファイルを Issue やコミットに添付しないでください。
