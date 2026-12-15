[한국어](verification.md) · [English](verification.en.md) · [日本語](verification.ja.md) · [简体中文](verification.zh-CN.md) · [繁體中文](verification.zh-TW.md) · [Tiếng Việt](verification.vi.md) · **[Русский](verification.ru.md)**

# Проверка v1.2.0

[← Вернуться к README на русском](README.ru.md)

## Файлы релиза

Скачайте ZIP для Windows и `SHA256SUMS.txt` со [страницы релиза v1.2.0](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0) и выполните следующие команды в папке загрузок. Убедитесь, что полученная сумма SHA-256 совпадает с указанной в списке для ZIP-файла Windows.

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

В папке `TB371FC-Flash` внутри ZIP для Windows находятся исполняемый файл, [руководство пользователя](../README.txt) и перечисленные ниже компоненты. Суммы SHA-256 этих компонентов приведены в файле [runtime.sha256](runtime.sha256).

| Компонент | Файлы |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| Средства передачи в режиме EDL и загрузчик | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Библиотека среды выполнения Windows | `libwinpthread-1.dll` |
| USB-драйвер Qualcomm | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

Эти внешние компоненты поставляются отдельно от файлов, создаваемых при сборке Rust. Репозиторий не содержит исходного кода или отдельных лицензий этих компонентов. Зависимости Rust и их версии перечислены в [Cargo.lock](../Cargo.lock).

## Дополнительные проверки

Команда `cargo test --locked` запускает 65 основные проверки. Ещё семь проверок запускайте по отдельности при наличии необходимого окружения. Вместо папок из примера укажите пути к своим данным.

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

- При проверке прошивок тест ищет XML и указанные в них файлы в исходных ZIP-архивах из [тестового каталога](../src/catalog_test_fixture.json). Актуальный каталог приложение запрашивает отдельно.
- Для проверки журналов используйте папку, которая содержит только файлы `flash-*.log` от передач, завершившихся успешно.
- Проверка устройств в Windows считывает сведения об устройствах в режиме 9008 и состоянии драйверов на текущем ПК.

Перед запуском оставшихся двух проверок скопируйте папку `tools` из релиза **рядом с исполняемым файлом тестов**. Путь к тестовому EXE указан в выводе `cargo test --locked --no-run`. Не добавляйте в эту папку инструменты для других устройств.

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

Для проверки расположения на шине USB подключите один TB371FC с авторизованным доступом по ADB к ПК с установленным драйвером. Тест дважды считывает расположение устройства на шине USB и сравнивает результаты без перезагрузки и прошивки. Не прикладывайте пользовательские журналы, идентификаторы устройств и личные файлы к задачам GitHub или коммитам.
