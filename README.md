# FluxDown 0.1 — Windows x64

Ứng dụng Rust + Tauri 2, giao diện HTML/CSS/JS cục bộ trên WebView2. Viết độc lập theo [danh sách tính năng File Centipede](https://github.com/filecxx/FileCentipede/tree/d329bd2f00ebb0051983573d687bca667ada2b3f), không dùng mã C++ hay thư viện thương mại của dự án đó. Backend gốc đóng; đây không phải bản port 1:1. Một số giao thức dùng chương trình riêng, không phải Rust thuần.

## Chạy

Giải nén toàn bộ FluxDown-win64.zip và chạy FluxDown/fluxdown.exe. Cần Windows 10/11 x64 và Microsoft Edge WebView2 Runtime. Không tách các file EXE. Bản build cục bộ chưa ký số.

- Ctrl+N thêm tác vụ, Ctrl+F tìm kiếm, Esc đóng hộp thoại. Dán từng URL trên từng dòng. Chọn HTTP × 8 để tải phân đoạn; HTTP / FTP để lưu nguyên tệp kể cả manifest. Nhấn tên tệp để xem chi tiết. Tạm dừng trước khi sửa URL/giới hạn. Bấm dấu kiểm khi ghi live để yêu cầu FFmpeg kết thúc và lưu MP4; tạm dừng luồng rồi tiếp tục sẽ tải lại từ đầu.
- Cài đặt: chọn thư mục, số tác vụ đồng thời, ngôn ngữ. Quy tắc áp dụng từ trên xuống cho hộp thêm mới, khớp chính xác tên miền hoặc *; ví dụ: example.org | Video | 2048 | socks5://127.0.0.1:1080. Proxy HTTP thường hỗ trợ danh sách ngăn bằng ;, chế độ bắt buộc, ưu tiên, dự phòng hoặc luân phiên. Chỉ chế độ ưu tiên/dự phòng mới chủ động thử kết nối trực tiếp khi đã điền proxy. Các engine khác có tùy chọn riêng, không áp dụng bộ quy tắc định tuyến HTTP.
- Máy chủ từ xa: chạy .\rclone.exe config trong thư mục ứng dụng để tạo kết nối, dùng tên từ 2 ký tự gồm chữ/số ASCII, _ hoặc -. Với SFTP, cấu hình known_hosts_file để xác minh máy chủ. Sau đó chọn Làm mới trong app. Tải xuống tạo thư mục riêng. Rclone dùng --immutable khi truyền.
- Chia sẻ tệp: mặc định chỉ trên loopback. Chỉ bật LAN trên mạng tin cậy. HTTP không mã hóa; bất cứ ai có đường dẫn phiên đều có quyền đọc các tệp đã chọn. Duyệt từng URL trước khi tải. Đóng hộp thoại không dừng máy chủ. Bấm Dừng chia sẻ hoặc thoát.
- Xem [tiện ích Chrome, Edge, Firefox](extension/README.md). Không tự cài vào trình duyệt.
- Công cụ tạo tệp cần tên đích mới, có phần mở rộng phù hợp (.torrent, .mp4…). Khi ghép video/âm thanh, chọn video trước. Kiểm tra thứ tự hiển thị trước khi nối file.
- Dòng lệnh khi ứng dụng chưa chạy: `fluxdown.exe curl -o example.zip https://example.org/file` mở biểu mẫu để xác nhận, không thực thi lệnh shell. Đọc một tập con các cờ phổ biến; xem src/cli.rs.

## Mức hỗ trợ

| Nhóm | Đã triển khai | Giới hạn |
|---|---|---|
| HTTP(S) | Rust ureq, tiến trình, Range + If-Range, giới hạn KB/s, cookie, User-Agent, Referer, header, URL thay thế, mirror, HTTP HEAD, proxy, chế độ 8 kết nối bằng aria2c | Không có validator phù hợp sẽ tải lại. Không chuyển tiếp header tùy chỉnh qua redirect hoặc sang mirror. Không dùng header riêng trong chế độ 8 kết nối. Chưa có POST tùy chỉnh, cấu hình CDN chuyên biệt hay proxy PAC của Windows. |
| Hàng đợi | Lưu JSON, tạm dừng/tiếp tục, lịch sử, tìm kiếm, nhóm, thống kê theo danh sách, giao diện Việt/Anh và sáng/tối | Mở lại ở trạng thái tạm dừng. Tốc độ và dung lượng là ước tính với engine ngoài; chưa có tiến độ byte tải lên. Bộ lọc chưa có trình xây dựng biểu thức phức tạp. |
| Địa chỉ | Thunder, FlashGet, QQDL, hash 40 hex, Magnet, fileu:0/filec:0 base64 JSON, URL đơn hoặc mảng JSON dùng uri/url | Không đăng ký protocol handler Windows. Không giải mã định dạng riêng có mật khẩu. Không nhập toàn bộ tham số JSON gốc. |
| BitTorrent | aria2c, Magnet, tệp .torrent, tracker, giới hạn upload/download và thời gian seed, chỉ lấy metadata, lưu metadata trong thư mục tác vụ, tạo torrent v1 đơn tệp, chuyển sang Magnet | Không có WebTorrent, chưa có chọn từng file trong torrent hay chỉnh tracker lúc đang chạy. IP có thể hiển thị cho peer. |
| Media | FFmpeg: HLS/M3U8, DASH/MPD, audio/video, live, mux, remux TS, chuyển H.264/AAC | Tùy manifest và codec, AES-128 theo FFmpeg, không DRM; chưa có trình chọn rendition riêng. |
| Remote | FTP/FTPS qua curl; FTP(S), SFTP, WebDAV(S) qua rclone; duyệt, cache, tìm, tạo thư mục, đổi tên, sao chép, tải lên/xuống file hoặc cây thư mục | Không có SSH shell, không đủ mọi thao tác quản trị của bản gốc. |
| Công cụ | SHA-256/SHA-1, URI, Base64, Regex Rust, kiểm tra/trích xuất proxy, nối nhị phân, biên dịch chuỗi UI bằng JSON, HTTP server có Range, nhận yêu cầu tải từ xa | Không tương thích gói ngôn ngữ gốc, không có Gloryhole hay RPC tương thích File Centipede. |
| Trình duyệt | Quét tab theo yêu cầu gồm media, Magnet, URL; sao chép hoặc gửi HTTP(S) tới app để duyệt | Không chặn toàn bộ download hệ thống, không thu cookie nền. |

## Dữ liệu

Hàng đợi lưu ở %LOCALAPPDATA%\app.fluxdown.desktop\queue.json. Header riêng chỉ nằm trong bộ nhớ; sau khi mở lại phải nhập lại. URL, mirror, đường dẫn và proxy có thể chứa thông tin nhạy cảm, lưu dạng văn bản. Không đặt mật khẩu trong URL/luật. Lịch sử thư mục remote được cache cục bộ. Xóa tác vụ không xóa file đã tải hoặc phần tải dở .fluxdown-*.part. Tệp hoàn tất không ghi đè đích có sẵn. Không mở tệp tải về nếu không tin nguồn.

## Phát triển

Cần Rust stable MSVC, Visual Studio Build Tools với C++ và Windows SDK, WebView2. FFmpeg trên PATH, curl.exe của Windows. Từ thư mục dự án chạy PowerShell:

```powershell
.\engines.ps1
cargo build --locked
$env:PATH="$(Resolve-Path target/release);$env:PATH"
cargo test --locked -- --include-ignored
node extension/collect.test.cjs
.\portable.ps1
```

engines.ps1 lấy aria2 1.37.0 (SHA-256 theo manifest winget) và rclone 1.70.3 (SHA256SUMS chính thức). portable.ps1 đóng gói bản FFmpeg có trên máy. Đây là gói dùng cục bộ; trước khi phân phối lại, xem giấy phép và nghĩa vụ cung cấp nguồn tương ứng của các binary bên thứ ba. Biểu tượng giao diện: Lucide, xem ui/Lucide-LICENSE.txt.

Các test dùng dữ liệu giả, thư mục tạm và localhost. Chưa xác minh mọi giao thức trên mạng thật, mọi server, tiện ích đã cài thật hoặc máy Windows sạch.
