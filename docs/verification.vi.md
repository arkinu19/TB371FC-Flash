[한국어](verification.md) · [English](verification.en.md) · [日本語](verification.ja.md) · [简体中文](verification.zh-CN.md) · [繁體中文](verification.zh-TW.md) · **[Tiếng Việt](verification.vi.md)** · [Русский](verification.ru.md)

# Cách xác minh v1.2.0

[← Quay lại README tiếng Việt](README.vi.md)

## Tệp phân phối

Tải gói ZIP cho Windows và tệp `SHA256SUMS.txt` từ [bản phát hành v1.2.0](https://github.com/arkinu19/TB371FC-Flash/releases/tag/v1.2.0), rồi chạy các lệnh sau trong thư mục tải xuống. Kiểm tra xem giá trị SHA-256 in ra có khớp với mã băm của gói ZIP cho Windows trong danh sách hay không.

```powershell
Get-FileHash .\TB371FC-Flash-Windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Thư mục `TB371FC-Flash` trong gói ZIP cho Windows chứa tệp thực thi, [hướng dẫn sử dụng](../README.txt) và các tệp cần khi chạy ứng dụng được liệt kê bên dưới. Xem mã SHA-256 của từng tệp trong [runtime.sha256](runtime.sha256).

| Loại | Tệp |
| --- | --- |
| Android Platform Tools | `adb.exe`, `fastboot.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll` |
| Công cụ truyền EDL và trình nạp | `QSaharaServer.exe`, `fh_loader.exe`, `prog_firehose_ddr.elf` |
| Thư viện chạy trên Windows | `libwinpthread-1.dll` |
| Trình điều khiển USB Qualcomm | `qcser.inf`, `qcser.cat`, `serial/amd64/qcusbser.sys` |

Các tệp trên là thành phần bên ngoài, tách riêng khỏi những tệp do quá trình biên dịch Rust tạo ra. Kho này không cung cấp mã nguồn hay giấy phép riêng của các tệp đó. Các thành phần phụ thuộc của Rust và phiên bản tương ứng được ghi trong [Cargo.lock](../Cargo.lock).

## Kiểm thử tùy chọn

Lệnh mặc định `cargo test --locked` chạy 65 bài kiểm thử. Chỉ chạy riêng từng bài trong số 7 bài kiểm thử bổ sung khi đã chuẩn bị môi trường cần thiết. Hãy thay các đường dẫn thư mục trong ví dụ dưới đây bằng đường dẫn đến dữ liệu thực tế.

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

- Bài kiểm thử firmware xác nhận rằng các tệp XML và các tệp được XML tham chiếu có trong các gói ZIP gốc được liệt kê trong [danh sách kiểm thử](../src/catalog_test_fixture.json). Ứng dụng truy vấn riêng danh mục mới nhất khi chạy.
- Khi kiểm thử nhật ký, hãy dùng thư mục chỉ chứa các tệp `flash-*.log` của những lần truyền dữ liệu đã xác nhận thành công.
- Bài kiểm thử thiết bị trên Windows đọc trạng thái của thiết bị 9008 và trình điều khiển trên máy tính hiện tại.

Để chạy hai bài kiểm thử còn lại, hãy chép thư mục `tools` từ gói phân phối vào **cạnh tệp thực thi dùng để kiểm thử**. Xem kết quả của lệnh `cargo test --locked --no-run` để tìm đường dẫn đến tệp EXE kiểm thử. Không chép công cụ dành cho thiết bị khác vào thư mục này.

```powershell
$env:TB371FC_QA_READ_ONLY_USB = '1'
cargo test --locked polling_reports_missing_tools_and_recovers_on_next_scan -- --ignored
cargo test --locked verify_connected_usb_location_if_requested -- --ignored
```

Để kiểm thử vị trí kết nối USB, hãy kết nối một chiếc TB371FC đã cho phép kết nối ADB với máy tính đã cài trình điều khiển. Bài kiểm thử đọc vị trí USB hai lần rồi đối chiếu kết quả. Bài kiểm thử không khởi động lại thiết bị hay nạp firmware. Không đính kèm nhật ký người dùng, mã định danh thiết bị hoặc tệp cá nhân vào issue hay commit.
