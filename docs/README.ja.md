[한국어](../README.md) · [English](README.en.md) · **[日本語](README.ja.md)** · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [Tiếng Việt](README.vi.md) · [Русский](README.ru.md)

# TB371FC Flash

Lenovo **TB371FC** 専用の Windows x64 向けファームウェア書き込みツールです。Rust と egui で開発しています。

[Windows 版 ZIP をダウンロード](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [リリースと SHA-256](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [ファームウェアリポジトリ](https://github.com/arkinu19/TB371FC-OneUI9)

> **インストール前にデータをバックアップしてください。** フルインストール、純正ファームウェアへの復元、ブートローダーのロック状態の変更によって、データが消去されることがあります。手動の 9008 モードでは機種を自動判別できません。他の Android 端末を取り外し、対象が TB371FC であることを目視で確認してください。

[カーネル EDL パッチ 4 種](../kernel-edl/README.md)のうち、R9.3 用は **Original #1** と **KSU-Original #13** です。Android で USB デバッグを許可してください。起動情報が一致するスロット A のみ対応します。 **R10 · Optimized #18 / KSU-Optimized #17**

![Flash タブのプレビュー](flash.ja.png)

## 使い方

1. [リリース](https://github.com/arkinu19/TB371FC-Flash/releases/latest)から **TB371FC-Flash-Windows-x64.zip** をダウンロードし、書き込み可能な新しいフォルダーに展開します。
2. `tools` フォルダーと `driver` フォルダーを実行ファイルと同じ場所に置いたまま、`TB371FC-Flash.exe` を起動します。9008 ドライバーが未インストールの場合は、画面上部のインストールボタンを押し、Windows の管理者権限の確認画面で許可します。
3. **Flash** タブで、接続中の端末に適したパッケージとインストール条件を確認します。ダウンロードと SHA-256 の検証だけを先に行うこともできます。GitHub にファイルがない項目には、対応するローカルの ZIP または分割ファイルが必要です。
4. インストール時は、表示された案内とデータが消去される可能性を確認し、`TB371FC` と入力します。ADB から切り替える際は、同じ USB ポートを使用してください。手動で 9008 モードに接続する場合は、検出された COM ポートを 30 秒以内に確認してください。
5. 書き込み中は USB を抜いたり、アプリを強制終了したりしないでください。完了後、タブレットが起動することを確認します。結果が不明な場合は、再試行の前に保存先フォルダーの `flash-*.log` を確認してください。

### 接続と転送

| 段階 | 動作 |
| --- | --- |
| ADB、Fastboot、9008 | 約 1 秒ごとに状態を確認します。ロック状態の変更中は自動確認を一時停止します。 |
| ADB から EDL への切り替え | 切り替え時の USB 位置の変更を許可します。9008 端末は 1 台に限定し、転送直前に再確認します。 |
| 9008 の接続 | 最大 90 秒待機します。Windows の一時的なデバイス認識エラーが発生した場合は再確認します。 |
| Sahara ローダーの転送 | 60 秒を超えた場合、パーティションへの書き込みを始める前に中止します。 |
| パーティションへの書き込み | 60 秒間進捗がなければ警告し、以降は 30 秒ごとに通知します。自動で強制終了することはありません。 |

同じポートに別の端末を差し替えた場合は検出できません。純正カーネルを復元するには、ADB の許可と起動情報の確認が必要です。ブートローダーを再ロックする前に、現在のファームウェアがロック状態で起動できることを確認してください。

## ファームウェアとソースコード

このリポジトリでは、書き込みツールのソースコードと Windows 版のリリースを管理しています。アプリは起動時と以降 90 秒ごとに、既存の[ファームウェアカタログ](https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher)と同リポジトリの通常リリースを確認します。ROM イメージ、個別の `sn.img`、ユーザー設定、ログはソースに含まれません。

### Windows でビルドする

Windows x64、Rust の MSVC ツールチェーン、MSVC C++ ビルドツール、Windows SDK が必要です。v1.2.0 は Rust 1.100.1 を使用して Windows 上で検証しました。

```powershell
git clone https://github.com/arkinu19/TB371FC-Flash.git
Set-Location TB371FC-Flash
cargo test --locked
cargo build --release --locked
.\target\release\TB371FC-Flash.exe --ui-smoke
```

`--ui-smoke` は端末にコマンドを送信せず、UI を開いて閉じます。通常の使用時は、**同じバージョン**の Windows 版 ZIP に含まれる `tools` フォルダーと `driver` フォルダーを、ビルドした EXE と同じ場所にコピーしてください。アプリはファームウェア ZIP から Windows 実行ファイルを取り出さず、書き込みに使用するローダーとツールのハッシュを確認します。

標準テストは別途 ROM を用意せずに実行できます。実際のファームウェア ZIP、成功ログ、USB デバイス、または Windows ドライバーの状態を必要とするテストは任意です。[検証方法と同梱ファイル](verification.ja.md)を参照してください。
