[한국어](../README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · **[Tiếng Việt](README.vi.md)** · [Русский](README.ru.md)

# TB371FC Flash

Công cụ nạp firmware trên Windows x64 dành riêng cho Lenovo **TB371FC**, được viết bằng Rust và egui.

[Tải ZIP cho Windows](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [Bản phát hành và SHA-256](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [Kho firmware](https://github.com/arkinu19/TB371FC-OneUI9)

> **Hãy sao lưu dữ liệu trước khi cài đặt.** Cài đặt đầy đủ, khôi phục firmware gốc hoặc thay đổi trạng thái khóa của bộ nạp khởi động có thể xóa dữ liệu. Ở chế độ 9008 thủ công, ứng dụng không thể tự nhận dạng mẫu thiết bị. Hãy ngắt kết nối các thiết bị Android khác và tự kiểm tra để chắc chắn rằng thiết bị cần nạp là TB371FC.

Chọn [gói kernel đã ký](../kernel-edl/README.md). Không cần đăng ký kernel hiện tại. Nếu chỉ có một bản nền, ứng dụng tự chọn. Nếu có nhiều bản, hãy chọn bản nền đã cài ban đầu. Dừng lại nếu không chắc chắn. Ở chế độ 9008, ngắt các thiết bị khác và tự xác nhận TB371FC, khe A đang hoạt động và cổng COM.

![Xem trước thẻ Flash](flash.vi.png)

## Bắt đầu

1. Tải **TB371FC-Flash-Windows-x64.zip** từ trang [bản phát hành](https://github.com/arkinu19/TB371FC-Flash/releases/latest) và giải nén vào một thư mục mới mà bạn có quyền ghi.
2. Giữ hai thư mục `tools` và `driver` cạnh tệp thực thi rồi chạy `TB371FC-Flash.exe`. Nếu chưa có trình điều khiển 9008, hãy bấm nút cài đặt ở đầu cửa sổ và chấp nhận yêu cầu cấp quyền quản trị của Windows.
3. Trong thẻ **Flash**, kiểm tra gói phù hợp với thiết bị đang kết nối và các điều kiện cài đặt. Bạn có thể tải tệp và kiểm tra SHA-256 trước khi cài đặt. Mục nào không có tệp trên GitHub sẽ cần tệp ZIP hoặc các phần tệp tương ứng có sẵn trên máy.
4. Khi cài đặt, hãy đọc hướng dẫn, lưu ý khả năng dữ liệu bị xóa và nhập `TB371FC`. Giữ nguyên cổng USB khi chuyển từ ADB. Nếu kết nối ở chế độ 9008 thủ công, bạn cần xác nhận cổng COM được phát hiện trong vòng 30 giây.
5. Trong khi ghi, không rút cáp USB hoặc buộc ứng dụng thoát. Sau khi hoàn tất, kiểm tra xem máy tính bảng có khởi động được không. Nếu kết quả chưa rõ, hãy xem `flash-*.log` trong thư mục lưu trước khi thử lại.

### Kết nối và truyền dữ liệu

| Giai đoạn | Hoạt động |
| --- | --- |
| ADB, Fastboot, 9008 | Kiểm tra trạng thái khoảng mỗi giây. Tạm dừng kiểm tra tự động trong khi thay đổi trạng thái khóa. |
| Chuyển từ ADB sang EDL | Cho phép vị trí USB thay đổi khi chuyển chế độ. Chỉ chấp nhận một thiết bị 9008 và kiểm tra lại trước khi truyền. |
| Kết nối 9008 | Không giới hạn thời gian. Xác nhận lại cổng nếu kết nối sau 90 giây. |
| Truyền trình nạp Sahara | Có thể dừng kiểm tra PC, chờ kết nối, truyền trình nạp hoặc đọc trước khi ghi tại bảng nhật ký. Thiết bị có thể vẫn ở chế độ EDL. |
| Ghi phân vùng | Cảnh báo nếu tiến độ không tăng trong 60 giây, sau đó thông báo mỗi 30 giây. Ứng dụng không tự buộc dừng quá trình ghi. |
| Hoàn tất | Ghi và xác minh dấu khởi động thành công cho khe A trước khi khởi động lại, để bootloader không vô hiệu hóa khe sau bảy lần khởi động. Bỏ qua và thông báo nếu khe B đang hoạt động hoặc bảng phân vùng khác dự kiến. |

Ứng dụng không thể phát hiện việc thay một thiết bị bằng thiết bị khác trên cùng một cổng. Khôi phục kernel gốc theo cách cũ yêu cầu ADB đã được cấp quyền. Trước khi khóa lại bộ nạp khởi động, hãy kiểm tra xem firmware đã cài đặt có thể khởi động khi bộ nạp bị khóa hay không.

## Firmware và mã nguồn

Kho này lưu mã nguồn của công cụ nạp firmware và các bản phát hành cho Windows. Khi khởi động và sau đó cứ mỗi 90 giây, ứng dụng truy vấn [danh mục firmware](https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher) hiện có và các bản phát hành thông thường trong cùng kho đó. Mã nguồn không bao gồm các ảnh ROM, tệp `sn.img` riêng, cài đặt người dùng và nhật ký.

### Biên dịch trên Windows

Cần có Windows x64, bộ công cụ Rust MSVC, công cụ biên dịch MSVC C++ và Windows SDK. Phiên bản v1.2.0 đã được kiểm thử trên Windows bằng Rust 1.100.1.

```powershell
git clone https://github.com/arkinu19/TB371FC-Flash.git
Set-Location TB371FC-Flash
cargo test --locked
cargo build --release --locked
.\target\release\TB371FC-Flash.exe --ui-smoke
```

Tùy chọn `--ui-smoke` mở rồi đóng giao diện mà không gửi lệnh tới thiết bị. Khi sử dụng bình thường, hãy chép các thư mục `tools` và `driver` từ gói ZIP cho Windows **cùng phiên bản** vào cạnh tệp EXE vừa biên dịch. Ứng dụng không lấy tệp thực thi Windows từ gói ZIP firmware và kiểm tra mã băm của trình nạp cùng các công cụ dùng để nạp firmware.

Có thể chạy bộ kiểm thử mặc định mà không cần ROM riêng. Các bài kiểm thử cần gói ZIP firmware thực tế, nhật ký truyền thành công, thiết bị USB hoặc trạng thái trình điều khiển Windows là tùy chọn. Xem [cách xác minh và các tệp đi kèm](verification.vi.md).
