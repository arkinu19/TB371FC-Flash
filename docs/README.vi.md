[한국어](../README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · **[Tiếng Việt](README.vi.md)** · [Русский](README.ru.md)

# TB371FC Flash

Công cụ nạp firmware trên Windows x64 dành riêng cho Lenovo **TB371FC**, được viết bằng Rust và egui.

[Tải ZIP cho Windows](https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/TB371FC-Flash-Windows-x64.zip) · [Bản phát hành và SHA-256](https://github.com/arkinu19/TB371FC-Flash/releases/latest) · [Kho firmware](https://github.com/arkinu19/TB371FC-OneUI9)

> **Hãy sao lưu dữ liệu trước khi cài đặt.** Cài đặt đầy đủ, khôi phục firmware gốc hoặc thay đổi trạng thái khóa của bộ nạp khởi động có thể xóa dữ liệu. Ở chế độ 9008 thủ công, ứng dụng không thể tự nhận dạng mẫu thiết bị. Hãy ngắt kết nối các thiết bị Android khác và tự kiểm tra để chắc chắn rằng thiết bị cần nạp là TB371FC.

Chọn [gói kernel đã ký](../kernel-edl/README.md). Không cần đăng ký kernel hiện tại. Nếu chỉ có một bản nền, ứng dụng tự chọn. Nếu có nhiều bản, hãy chọn bản nền đã cài ban đầu. Dừng lại nếu không chắc chắn. Ở chế độ 9008, ngắt các thiết bị khác và tự xác nhận TB371FC, khe A đang hoạt động và cổng COM.

## v2.1.4 · Khôi phục thử lại đặt lại 9008 khi hết thời gian chờ phản hồi đầu tiên

Đã sửa lỗi bỏ qua lần thử lại đặt lại trạng thái 9008 (`-k`) khi chờ phản hồi Sahara đầu tiên (`SAHARA_WAIT_HELLO`) bị dừng sau 30 giây mà không nhận được byte nào. Flash hiện chỉ kiểm tra lại thiết bị kết nối và thử đặt lại 9008 một lần khi lần chờ đầu kết thúc sạch với 0 byte. Nếu đã nhận được dữ liệu hoặc hết thời gian trong lúc đặt lại, ứng dụng vẫn dừng ngay mà không thử lại.

## v2.1.3 · Tải danh sách gói qua proxy

Nếu không kết nối được với `raw.githubusercontent.com`, Flash sẽ yêu cầu cùng một tệp danh sách qua API GitHub thêm một lần. Flash vẫn kiểm tra chứng chỉ và gói như trước. Nếu cả hai lần đều thất bại, ứng dụng giữ danh sách đã tải gần nhất cho đến khi đóng. Hãy xem thông báo trên màn hình và nhật ký hoạt động. Sau khi thử lại qua API, danh sách sẽ tự làm mới sau 5 phút. Bạn vẫn có thể làm mới thủ công bất cứ lúc nào.

## v2.1.2 · Khóa lại bootloader

Giống như tập lệnh R5, chức năng khóa lại riêng không kiểm tra tên sản phẩm Fastboot và không yêu cầu phiên ADB trước đó. Chỉ kết nối một TB371FC trong suốt quá trình. Nếu đã khóa, ứng dụng chỉ yêu cầu khởi động lại. Nếu chưa khóa và `partition-size:proinfo` trả về giá trị trống, ứng dụng sẽ dừng. Flash không tạo phân vùng hay sửa GPT.

## v2.1.1 · Khóa lại bootloader

Flash tự chuyển từ fastbootd sang Fastboot của bootloader. Nếu đã khóa, máy chỉ khởi động lại. Nếu đã mở khóa, Flash kiểm tra `proinfo` rồi gửi lệnh khóa một lần. **Xác nhận trên máy tính bảng sẽ xóa dữ liệu.** Hãy sao lưu trước và chỉ dùng ROM đã được kiểm chứng có thể khởi động khi khóa. Dùng phím âm lượng chọn `LOCK THE BOOTLOADER`, rồi nhấn nút nguồn để xác nhận. Nếu mất phản hồi, hãy kiểm tra máy trước khi thử lại. Khóa lại và cài đặt đầy đủ vẫn là hai thao tác riêng.

## v2.1.0 · Sahara / Firehose

Nếu nhận được phản hồi Firehose XML trong khi kết nối Sahara, quá trình truyền sẽ bị hủy. Hãy nhấn giữ nút nguồn để thoát khỏi chế độ 9008 rồi vào lại. Thời gian chờ phản hồi đầu tiên là 30 giây, thời gian chờ phản hồi sau khi đặt lại là 20 giây và việc truyền loader tối đa 120 giây cho mỗi lần thử. Giới hạn này không áp dụng cho việc ghi phân vùng.

## v2.0.8 · R14.1 · EDL

Nếu TB371FC đã cài R14.1 và không khởi động được sau khi cài V3, hãy mở “Đổi kernel” trong Flash 2.0.8, chọn NonRoot V9 #101 hoặc KernelSU-Next V9 #102 và chỉ kết nối một máy ở chế độ 9008. Không cần khởi động Android hay cấp quyền gỡ lỗi USB. Hãy tự xác nhận phiên bản R14.1 và khe A vì 9008 không đọc được phiên bản OTA. Flash sẽ dừng trước khi ghi nếu nền hệ thống không khớp. Không cần đặt lại máy. Đã kiểm tra trên PC, chưa thử khôi phục trên thiết bị thật.

## Mới trong v2.0.7: dung lượng sau khi cài đầy đủ và cảnh báo mới

- Đã sửa lỗi dung lượng có thể hiển thị nhỏ hơn thực tế (ví dụ 64GB) sau khi cài đầy đủ. Ở lần khởi động đầu tiên, vùng dữ liệu được tạo lại theo toàn bộ dung lượng của máy. Các kiểu cài giữ dữ liệu không thay đổi. Mới chỉ thử trên PC, chưa xác nhận trên máy thật. Nếu dung lượng vẫn nhỏ, hãy khôi phục cài đặt gốc trong recovery.
- Màn hình sao lưu toàn bộ máy có thêm cảnh báo gỡ khóa máy trước khi sao lưu và khuyên nên sao lưu riêng.
- Trước khi cài đầy đủ, bạn phải đồng ý với tuyên bố miễn trừ trách nhiệm rằng máy có thể bị brick.

## Mới trong v2.0.6: hiển thị nội dung của công cụ 9008 trong nhật ký

- Toàn bộ nội dung do các công cụ truyền dữ liệu 9008 (QSaharaServer và fh_loader) xuất ra giờ cũng hiện trong nhật ký của ứng dụng và có trong bản sao chép nhật ký. Ở 2.0.5, nội dung này chỉ được lưu trong tệp nhật ký chẩn đoán.
- QSaharaServer xuất chi tiết hơn từng bước kết nối.
- Nếu máy hoàn toàn không phản hồi, ứng dụng đặt lại trạng thái 9008 và thử kết nối thêm một lần. Một số thiết bị không hỗ trợ việc đặt lại này.

## Mới trong v2.0.5: ghi đầy đủ nội dung của công cụ 9008

- Toàn bộ nội dung do các công cụ truyền dữ liệu 9008 (QSaharaServer và fh_loader) xuất ra được lưu trong nhật ký chẩn đoán, kể cả khi thành công, thất bại, bị hủy hoặc công cụ không khởi động được.
- Đường dẫn thư mục, số sê-ri, tên người dùng và tên PC được ẩn đi. Mã lỗi, cổng và tên tệp vẫn được giữ nguyên.

## Mới trong v2.0.4: ghi lại lỗi và cập nhật dễ hơn

- Khi công cụ truyền dữ liệu gặp lỗi, thông báo lỗi của nó được lưu trong nhật ký chẩn đoán. Đường dẫn, số sê-ri và tên người dùng được ẩn đi.
- Bản cập nhật được áp dụng ngay cả khi các cửa sổ Flash khác đang mở. Cửa sổ ở màn hình đầu tiên sẽ mở lại bằng phiên bản mới.
- Bạn chỉ cần chờ khi một cửa sổ khác đang cài đặt, sao lưu hoặc thực hiện tác vụ khác.

## Mới trong v2.0.3: kiểm tra trình điều khiển 9008

- Nếu chỉ còn thông tin cài đặt (INF) mà thiếu tệp trình điều khiển, ứng dụng sẽ báo cần cài đặt.
- Nhấn "Đã cài trình điều khiển 9008" để mở Cài đặt, nơi có thể cài lại bất cứ lúc nào.
- Trạng thái thay đổi ngay sau khi thêm hoặc gỡ trình điều khiển.

## Mới trong v2.0.2: cài kernel trên máy đã mở khóa

- Có thể cài kernel trên máy đã mở khóa bootloader, miễn là tính năng xác minh hệ thống (AVB) đang bật. Điều này chưa được xác nhận trên máy thật đã mở khóa, nên hãy sao lưu trước.
- Ứng dụng không cài kernel khi xác minh hệ thống đang tắt. Kernel mới sẽ bật lại xác minh và máy có thể không khởi động được.
- Nếu không đủ điều kiện, ứng dụng hiện lý do và lưu trạng thái khóa cùng trạng thái xác minh vào nhật ký chẩn đoán.

## Mới trong v2.0.1: danh sách buộc cập nhật

- Danh sách buộc cập nhật được lấy từ GitHub, nên gói mới sẽ hiện ra mà không cần cập nhật Flash.
- Trước khi ghi, ứng dụng kiểm tra mã băm của ảnh, bố cục phân vùng và việc kernel khớp với ảnh khởi động. Nếu không khớp, ứng dụng dừng trước khi ghi vào máy. Vị trí và kích thước ghi được cố định trong ứng dụng.
- Khi không có mạng, chỉ hiện các gói R12 078 và R12.2 đã có trên PC.

## Mới trong v2.0: màn hình hướng dẫn và sao lưu toàn bộ máy

- Chọn việc cần làm ở màn hình đầu tiên. Ứng dụng sẽ lần lượt hướng dẫn tải tệp, kết nối, xác nhận và cài đặt. Cách kết nối 9008 được minh họa bằng hình.
- **Sao lưu và khôi phục toàn bộ máy** lưu toàn bộ bộ nhớ vào PC dưới dạng ảnh theo từng sector, gồm hệ thống, ứng dụng, cài đặt và tài khoản. Phần trống không được lưu, nên PC cần khoảng dung lượng dữ liệu người dùng cộng 10–20 GiB và ít nhất 24 GiB trống khi bắt đầu. Dữ liệu đã xóa còn sót lại có thể làm bản sao lớn hơn. Trên ổ exFAT hoặc FAT32, hoặc khi chép thư mục sang nơi khác, bản sao có thể chiếm kích thước đầy đủ (khoảng 119 GiB với bản 128GB).
- **Sao lưu One UI → cài lại One UI → khôi phục One UI đã được xác nhận trên máy thật.** Sau khi khôi phục có thể phải đăng nhập lại tài khoản Samsung hoặc Google. Nếu sao lưu khi máy đang có khóa, sau khi khôi phục có thể không mở được khóa. Hãy gỡ khóa máy trước khi sao lưu. Có báo cáo rằng sau khi đi ZUI -> OneUI9 -> ZUI thì khôi phục được nhưng không mở được khóa. Hiện tại đừng tin cậy bản sao lưu của công cụ này. Nên sao lưu riêng. Chỉ khôi phục được vào đúng máy đã sao lưu. Nếu sau khi sao lưu bạn đã đặt lại máy, cập nhật hệ thống hoặc đổi trạng thái khóa bootloader, dữ liệu có thể không mở được và phải đặt lại máy.
- Thư mục sao lưu chứa thông tin cá nhân, hãy cất ở nơi an toàn. Khi khôi phục, ứng dụng không ghi vào vùng thông tin riêng của máy, khóa bảo mật, trạng thái khóa, firmware khởi động và bảng phân vùng.
- Trước khi khôi phục, ứng dụng so số sê-ri lưu trong máy với bản sao lưu và dừng nếu khác hoặc không đọc được. Nếu gói cài đặt định ghi vào vùng chứa khóa bảo mật hoặc thông tin riêng như `persist`, ứng dụng dừng trước khi ghi.
- Nút trình điều khiển 9008 ở phía trên cho biết trình điều khiển đã được cài hay chưa và cho phép cài ngay. Tốc độ USB của máy đang kết nối cũng được hiển thị.
- Các gói không có tệp trên GitHub lẫn trên PC sẽ không còn trong danh sách. Từ bản 2.0, Kernel Maker không còn nằm trong ZIP cho Windows.

![Màn hình đầu tiên](flash.vi.png)

## Bắt đầu

1. Tải **TB371FC-Flash-Windows-x64.zip** từ trang [bản phát hành](https://github.com/arkinu19/TB371FC-Flash/releases/latest) và giải nén vào một thư mục mới mà bạn có quyền ghi.
2. Giữ các thư mục `profiles`, `tools` và `driver` cạnh `TB371FC-Flash.exe` rồi chạy ứng dụng. Nếu thiếu driver 9008, hãy cài ở bước kết nối hoặc trong **Cài đặt** và chấp nhận yêu cầu quyền quản trị của Windows.
3. Chọn việc cần làm ở màn hình đầu tiên rồi chọn gói phù hợp với máy. Có thể tải và kiểm tra SHA-256 trước khi kết nối máy. Nếu GitHub không có tệp, cần có ZIP cục bộ khớp hoặc đủ các phần đã chia.
4. Kết nối máy và đánh dấu mọi mục xác nhận để bật nút bắt đầu. Khi tự kết nối 9008, hãy làm theo hình và xác nhận cổng COM tìm thấy đúng là máy của bạn.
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
