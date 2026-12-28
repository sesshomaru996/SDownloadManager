# S Download Manager 0.1 — Windows x64

Ứng dụng Rust + Tauri 2, giao diện HTML/CSS/JS cục bộ trên WebView2. Viết độc lập theo [danh sách tính năng File Centipede](https://github.com/filecxx/FileCentipede/tree/d329bd2f00ebb0051983573d687bca667ada2b3f), không dùng mã C++ hay thư viện thương mại của dự án đó. Backend gốc đóng; đây không phải bản port 1:1. Một số giao thức dùng chương trình riêng, không phải Rust thuần.

## Chạy

Giải nén toàn bộ SDownloadManager-win64.zip và chạy "S Download Manager/S Download Manager.exe". Cần Windows 10/11 x64 và Microsoft Edge WebView2 Runtime. Không tách các file EXE. Bản build cục bộ chưa ký số.

- Ctrl+N thêm tác vụ, Ctrl+F tìm kiếm, Esc đóng hộp thoại. Dán từng URL trên từng dòng. Chọn Tự nhận diện hoặc HTTP đa luồng thích ứng để xem từng khối; HTTP / FTP để lưu nguyên tệp kể cả manifest. Nhấn tên tệp để xem chi tiết. Tạm dừng trước khi sửa URL/giới hạn. Bấm dấu kiểm khi ghi live để yêu cầu FFmpeg kết thúc và lưu MP4; tạm dừng luồng rồi tiếp tục sẽ tải lại từ đầu.
- Ctrl+, mở **Cài đặt**. Chọn thư mục, ngôn ngữ và giao diện sáng/tối. Trong **Hàng đợi**, đặt tổng số tác vụ, số tác vụ theo máy chủ HTTP(S) của URL gốc (không tính riêng redirect hay mirror), số kết nối cho mỗi tệp HTTP phân đoạn (1–16), chế độ và KB/s mặc định mỗi tác vụ. FFmpeg không áp dụng giới hạn này. 0 ở ô giới hạn = không giới hạn. Có thể thêm ở trạng thái tạm dừng, tự tiếp tục khi mở lại hoặc bỏ qua URL trùng cùng đích đang tải, chờ, dừng hoặc tạm dừng. Không tự khởi động lại tác vụ tải lên hay tác vụ cần header riêng.
- **Quy tắc theo trang**: thêm từng dòng bằng biểu mẫu. Khi thêm thủ công, khớp tên miền chính xác từ trên xuống, dùng * ở cuối cho các trang còn lại. Tốc độ nhập riêng (kể cả 0) ưu tiên hơn quy tắc, sau đó mới đến mặc định. Proxy HTTP thường hỗ trợ danh sách ngăn bằng ;, chế độ bắt buộc, ưu tiên, dự phòng hoặc luân phiên. Chỉ chế độ ưu tiên/dự phòng mới chủ động thử kết nối trực tiếp khi đã điền proxy. Các engine khác không áp dụng bộ quy tắc định tuyến HTTP.
- **Máy chủ từ xa → Thêm máy chủ**: chọn FTP, FTPS explicit/implicit, SFTP hoặc WebDAV; nhập địa chỉ, tài khoản và mật khẩu, chọn **Kiểm tra và lưu**. Tên kết nối 2–64 ký tự chữ/số ASCII, _ hoặc -, không bắt đầu bằng -. SFTP cần tệp known_hosts đã xác minh. Ứng dụng thử đọc thư mục gốc trước khi lưu, không thay thế tên có sẵn. Mật khẩu lưu trong cấu hình rclone ở dạng có thể khôi phục, không phải kho mật khẩu. Ưu tiên FTPS, SFTP hoặc HTTPS thay vì giao thức không mã hóa. Tải xuống tạo thư mục riêng. Rclone dùng --immutable khi truyền.
- Chia sẻ tệp: mặc định chỉ trên loopback. Chỉ bật LAN trên mạng tin cậy. HTTP không mã hóa; bất cứ ai có đường dẫn phiên đều có quyền đọc các tệp đã chọn. Duyệt từng URL trước khi tải. Đóng hộp thoại không dừng máy chủ. Bấm Dừng chia sẻ hoặc thoát.
- **Cài đặt → Kết nối** mở thư mục [tiện ích Chrome, Edge, Firefox](extension/README.md). Chrome cần nạp thủ công qua chrome://extensions. Với Chrome trên Windows, chọn **Đăng ký** trong app, sau đó **Chrome · Native Messaging → Kiểm tra và lưu** trong tiện ích. Không cần bật chia sẻ HTTP. Nếu đã dùng bản cũ, gỡ và nạp lại thư mục extension để nhận đúng ID. Tiện ích tự bắt tải và hủy bản tải của trình duyệt; app hiện cửa sổ xác nhận (xem bên dưới). Các yêu cầu chờ nằm ở mục **Từ trình duyệt**. Gỡ đăng ký trước khi xóa app. Có thể dùng liên kết phiên HTTP cục bộ làm phương án dự phòng. Xem [đối chiếu IDM, AB Download Manager, File Centipede và FDM](docs/comparison.md).
- Công cụ tạo tệp cần tên đích mới, có phần mở rộng phù hợp (.torrent, .mp4…). Khi ghép video/âm thanh, chọn video trước. Kiểm tra thứ tự hiển thị trước khi nối file.
- Dòng lệnh khi ứng dụng chưa chạy: `"S Download Manager.exe" curl -o example.zip https://example.org/file` mở biểu mẫu để xác nhận, không thực thi lệnh shell. Đọc một tập con các cờ phổ biến; xem src/cli.rs.

## Bắt tải kiểu IDM

- Tiện ích (bản 0.4) mặc định tự bắt tải: giữ bản tải của trình duyệt, gửi link kèm Cookie, Referer, User-Agent, tên tệp và dung lượng sang app. App nhận thì bản gốc bị hủy; app không phản hồi thì trình duyệt tải tiếp. Tạm tắt 10 phút trong popup tiện ích hoặc menu chuột phải vào biểu tượng.
- App hiện cửa sổ xác nhận (tên tệp, dung lượng, hỗ trợ tải tiếp, thư mục, chế độ, hàng đợi) với Tải xuống, Tải sau, Tải bằng trình duyệt, Hủy. Nếu app đang tắt, nó tự khởi động ngầm. Ô "Luôn tải ngay, không hỏi lại" bỏ qua cửa sổ này.
- Khi tải xong hoặc lỗi, một cửa sổ nhỏ ở góc màn hình có nút Mở tệp, Mở thư mục, Thử lại (tắt trong Cài đặt, tự tắt ở chế độ yên lặng).
- Tiếp tục mọi khối sau khi dừng hoặc crash (tệp `.part.json`), lấy tên tệp từ Content-Disposition, "Cập nhật địa chỉ tải" cho link hết hạn, chống tải trùng với cả tác vụ đã xong và tệp trên đĩa, tải lô theo mẫu như `[001-100]`, theo dõi clipboard, đăng nhập theo trang (mã hóa DPAPI), checksum, tự giải nén, chế độ di động (thư mục `data` cạnh exe).
- Đề xuất cải tổ và việc còn lại: [docs/proposals.md](docs/proposals.md).

## Quản lý tải xuống

- **Chi tiết → Khối tải** (HTTP tích hợp): số kết nối đang truyền / tối đa, vùng byte (từ 0, gồm cả hai đầu), tiến độ, số byte đọc, ghi và trạng thái từng khối. Tự nhận diện và HTTP đa luồng thích ứng bắt đầu bằng một GET. Nếu có ETag mạnh, biết kích thước và không có header riêng, sau mỗi 120 ms có thể chia đôi phần còn lại lớn nhất (ít nhất 2 MiB). Chỉ nhận luồng bổ sung nếu máy chủ trả 206 đúng vùng và ETag. Dừng tăng khi bị từ chối hoặc trả toàn tệp. Không mặc định máy chủ luôn cho phép số luồng đã cấu hình. HTTP / FTP dùng một luồng. aria2 chỉ còn dùng cho BitTorrent và Magnet.
- Khi ngắt tải nhiều khối, chỉ giữ phần liên tục đầu tệp để tiếp tục; nếu ứng dụng bị đóng đột ngột giữa lúc chia khối, tải lại từ đầu để tránh lỗ trống. Lần thử lại tự động dùng một kết nối.
- **Cài đặt → Windows**: thông báo bật lên theo thiết lập Windows; tự mở theo danh sách đuôi tệp (ví dụ pdf, mp4) bằng ứng dụng mặc định. Chỉ chọn loại tệp và nguồn tin cậy. Không tự mở thư mục, torrent hay tác vụ tải lên. Nếu không ghi được dấu nguồn Internet, tệp không tự mở. Tắt máy chỉ áp dụng phiên hiện tại khi mọi mục đều thành công, cho phép hủy trong 60 giây và không ép đóng ứng dụng.
- **Cài đặt → Kết nối**: danh sách đuôi tệp phân cách bằng dấu phẩy ưu tiên hơn danh sách tiện ích khi bật tự bắt tải trong Chrome Native. Để trống để dùng danh sách của tiện ích. Sau khi đổi đường dẫn EXE, đăng ký lại Native Messaging và nạp lại tiện ích.

- **Chi tiết → Hoạt động**: biểu đồ 60 giây trong phiên, tốc độ tải và ghi, tiến độ, thời gian chạy, thời gian dự kiến còn lại, số kết nối và số lần thử lại. HTTP đo byte đọc và ghi của lần kết nối hiện tại, phần tiếp tục được tách riêng. Tốc độ tải và ghi HTTP dùng trung bình trượt khoảng 4 giây; tốc độ đỉnh lấy theo từng lần đo khoảng 1 giây. Ghi vào tệp chưa đồng nghĩa đã đồng bộ xuống ổ đĩa. I/O tiến trình ngoài có thể bao gồm dữ liệu không ghi vào tệp. Kết nối aria2 là số đo khi có báo cáo, không phải số kết nối cấu hình.
- **Thông tin tệp**: nguồn, đích, thời gian, giao thức, lịch, giới hạn và vị trí tiếp tục. Nút biểu đồ trên thanh tiêu đề mở thống kê 7 ngày. Lưu lượng HTTP tính dữ liệu thân phản hồi nhận được, kể cả tải lại; engine ngoài tính gần đúng theo mức tăng tiến độ, không tính toàn bộ chi phí giao thức. Số lượt hoàn tất chỉ tính tác vụ còn trong danh sách có mốc thời gian. Thống kê lưu cùng hàng đợi khi lưu trạng thái, có thể mất mẫu cuối nếu tắt ngang.
- **Cài đặt → Lịch tải**: tạo hàng đợi, đặt số lượt chạy đồng thời riêng và ngày/giờ máy tính cho phép bắt đầu. Không chọn ngày là luôn chạy; giờ trùng nhau là cả ngày; khoảng qua nửa đêm tính từ ngày bắt đầu. Không đánh thức máy, không ngắt tải đang chạy. Chọn hàng đợi và mức ưu tiên khi thêm hoặc khi sửa tác vụ đã dừng. Kéo thả hoặc dùng mũi tên trong chi tiết để đổi thứ tự trong cùng hàng đợi và mức ưu tiên. Bộ lọc hàng đợi giới hạn phạm vi nút dừng/tiếp tục tất cả.
- **Băng thông**: HTTP dùng chung phần còn lại sau khi dành hạn mức cho aria2, curl FTP và rclone tải xuống. Mỗi tiến trình ngoài nhận tối đa một phần theo số tác vụ đồng thời (chia 4 nếu không giới hạn), có thể dao động ngắn hạn. Tạm dừng các tiến trình tải ngoài trước khi đổi tổng. FFmpeg và tải lên không chịu giới hạn tổng này. Lỗi mạng tạm thời được thử lại với thời gian chờ tăng gấp đôi, tối đa 1 giờ; không tự thử lại ghi luồng và tải lên.
- **Chung**: bật tự phân thư mục theo đuôi tệp nếu muốn. Chỉ áp dụng tại đích mặc định, không đổi thư mục tự chọn khác, remote hoặc torrent. **Windows**: tùy chọn khởi động khi đăng nhập, thu nhỏ/đóng xuống khay và thông báo hoàn tất. Nhấp trái biểu tượng khay để mở; nhấp phải để thoát. Thông báo phụ thuộc cài đặt Windows.

## Mức hỗ trợ

| Nhóm | Đã triển khai | Giới hạn |
|---|---|---|
| HTTP(S) | Rust ureq, tiến trình, Range + If-Range, giới hạn KB/s, cookie, User-Agent, Referer, header, URL thay thế, mirror, HTTP HEAD, proxy, phân đoạn thích ứng hoặc aria2c | Không có validator phù hợp sẽ tải lại. Không chuyển tiếp header tùy chỉnh qua redirect hoặc sang mirror. Header riêng chuyển HTTP tích hợp về một kết nối. Chưa có POST tùy chỉnh, cấu hình CDN chuyên biệt hay proxy PAC của Windows. |
| Hàng đợi | Lưu JSON, tạm dừng/tiếp tục, lịch sử, tìm kiếm, nhóm, thống kê theo danh sách, giao diện Việt/Anh và sáng/tối | Mặc định tạm dừng khi mở lại. Tốc độ và dung lượng là ước tính với engine ngoài; chưa có tiến độ byte tải lên. Bộ lọc chưa có trình xây dựng biểu thức phức tạp. |
| Địa chỉ | Thunder, FlashGet, QQDL, hash 40 hex, Magnet, fileu:0/filec:0 base64 JSON, URL đơn hoặc mảng JSON dùng uri/url | Không đăng ký protocol handler Windows. Không giải mã định dạng riêng có mật khẩu. Không nhập toàn bộ tham số JSON gốc. |
| BitTorrent | aria2c, Magnet, tệp .torrent, tracker, giới hạn upload/download và thời gian seed, chỉ lấy metadata, lưu metadata trong thư mục tác vụ, tạo torrent v1 đơn tệp, chuyển sang Magnet | Không có WebTorrent, chưa có chọn từng file trong torrent hay chỉnh tracker lúc đang chạy. IP có thể hiển thị cho peer. |
| Media | FFmpeg: HLS/M3U8, DASH/MPD, audio/video, live, mux, remux TS, chuyển H.264/AAC | Tùy manifest và codec, AES-128 theo FFmpeg, không DRM; bảng nổi trong tiện ích chọn HLS và các tệp DASH độc lập, DASH phân đoạn dùng nguồn tổng. Âm thanh và hình riêng cần ghép. |
| Remote | FTP/FTPS qua curl; FTP(S), SFTP, WebDAV(S) qua rclone; duyệt, cache, tìm, tạo thư mục, đổi tên, sao chép, tải lên/xuống file hoặc cây thư mục | Không có SSH shell, không đủ mọi thao tác quản trị của bản gốc. |
| Công cụ | SHA-256/SHA-1, URI, Base64, Regex Rust, kiểm tra/trích xuất proxy, nối nhị phân, biên dịch chuỗi UI bằng JSON, HTTP server có Range, nhận yêu cầu tải từ xa | Không tương thích gói ngôn ngữ gốc, không có Gloryhole hay RPC tương thích File Centipede. |
| Trình duyệt | Quét tab, menu chuột phải, tự gửi HTTP(S) theo đuôi tệp và miền loại trừ nếu bật; duyệt trong Chia sẻ tệp | Không chuyển cookie hay tự hủy bản gốc. Nếu chọn tạm dừng bản gốc và từ chối yêu cầu, cần tiếp tục trong trình duyệt. |

## Dữ liệu

Cấu hình Windows lưu tại desktop.json và tùy chọn khởi động dùng HKCU Run. Yêu cầu Chrome Native Messaging lưu dạng văn bản tại chrome-inbox.json cho đến khi duyệt/từ chối; URL có thể chứa token. Hàng đợi lưu ở %LOCALAPPDATA%\app.fluxdown.desktop\queue.json. Header riêng chỉ nằm trong bộ nhớ; sau khi mở lại phải nhập lại. URL, mirror, đường dẫn và proxy có thể chứa thông tin nhạy cảm, lưu dạng văn bản. Không đặt mật khẩu trong URL/luật. Lịch sử thư mục remote được cache cục bộ. “Chọn tất cả” và “Xóa đã hoàn tất” chỉ áp dụng trong danh sách đang hiển thị. Tạm dừng tác vụ đang chạy trước khi xóa. Xóa tác vụ sẽ xóa phần tải dở; tệp hoàn tất chỉ bị xóa nếu đánh dấu tùy chọn xóa trên ổ đĩa. Tệp hoàn tất không ghi đè đích có sẵn. Không mở tệp tải về nếu không tin nguồn.

## Phát triển

Cần Rust stable MSVC, Visual Studio Build Tools với C++ và Windows SDK, WebView2. FFmpeg trên PATH, curl.exe của Windows. Từ thư mục dự án chạy PowerShell:

```powershell
.\engines.ps1
cargo build --locked
$env:PATH="$(Resolve-Path target/release);$env:PATH"
cargo test --locked -- --include-ignored
node extension/collect.test.cjs
node extension/capture.test.cjs
node extension/media.test.cjs
.\portable.ps1
```

engines.ps1 lấy aria2 1.37.0 (SHA-256 theo manifest winget) và rclone 1.70.3 (SHA256SUMS chính thức). portable.ps1 đóng gói bản FFmpeg có trên máy. Đây là gói dùng cục bộ; trước khi phân phối lại, xem giấy phép và nghĩa vụ cung cấp nguồn tương ứng của các binary bên thứ ba. Biểu tượng giao diện: Lucide, xem ui/Lucide-LICENSE.txt.

Các test dùng dữ liệu giả, thư mục tạm và localhost. Chưa xác minh mọi giao thức trên mạng thật, mọi server, tiện ích đã cài thật hoặc máy Windows sạch.
