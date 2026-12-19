# Đề xuất cải tổ chức năng — S Download Manager

Bản đánh giá mã nguồn thực tế và đề xuất tái cấu trúc chức năng cho **S Download Manager**, đối chiếu kinh nghiệm thiết kế từ IDM, Free Download Manager (FDM), Motrix, AB Download Manager (ABDM), FileCentipede, Persepolis, JDownloader và ADM (Android).

## 1. Tóm tắt hiện trạng theo module

- **Khởi tạo & IPC (`src/main.rs`, `src/cli.rs`):** Khởi chạy Tauri 2, khóa đơn phiên (`queue.lock`), cung cấp các lệnh IPC (`snapshot`, `add`, `edit`, `control`, `reorder`, `configure`...) và đọc cờ dòng lệnh kiểu `curl`/`wget`/`aria2c` khi mở app.
- **Hàng đợi & Lập lịch (`src/queue.rs`):** Quản lý `Queue`/`Job`/`Preferences`/`Lane`, lưu JSON nguyên tử (`queue.json`), vòng lặp lập lịch 180ms, ưu tiên tác vụ, giới hạn đồng thời tổng/theo host/theo hàng đợi, khung giờ theo thứ, thử lại lũy thừa, giải mã link (`thunder://`, `flashget://`, `qqdl://`, `fileu:0`/`filec:0`, hex40) và thống kê lưu lượng 7 ngày.
- **Truyền tải đa engine (`src/transfer.rs`):** Tải HTTP(S) tích hợp bằng `ureq` (chia khối động >= 2 MiB khi có ETag mạnh, điều tốc `pace`, xoay vòng mirror/proxy) và gọi tiến trình phụ gắn Windows Job Object: `aria2c` (HTTP phân đoạn, BitTorrent, metadata), `curl` (FTP/FTPS), `ffmpeg` (HLS/DASH/live MP4), `rclone` (remote download/upload).
- **Tự phân loại (`src/organize.rs`):** Tự đẩy tệp tại thư mục mặc định vào 5 thư mục con cố định (`Video`, `Music`, `Archives`, `Documents`, `Images`) theo đuôi tệp.
- **Tích hợp Windows (`src/desktop.rs`):** Khay hệ thống (`tray-icon`), tự khởi động qua `HKCU\...\Run`, thông báo bong bóng `Shell_NotifyIconW`, tự mở tệp kèm dấu `Zone.Identifier` và hẹn giờ tắt máy 60 giây.
- **Cầu nối trình duyệt & Chia sẻ HTTP (`src/native.rs`, `src/server.rs`):** Native Messaging cho Chrome lưu tối đa 32 yêu cầu vào `chrome-inbox.json` chờ duyệt; máy chủ HTTP cục bộ/LAN vừa chia sẻ tệp (hỗ trợ `Range`) vừa nhận form `POST` gửi URL chờ duyệt.
- **Máy chủ từ xa & Công cụ (`src/remote.rs`, `src/tools.rs`):** Quản lý kết nối và duyệt/tạo/đổi tên/sao chép FTP(S)/SFTP/WebDAV qua `rclone`; công cụ tính SHA-256/SHA-1, tạo `.torrent`/Magnet, nối file nhị phân, mux/remux/transcode FFmpeg, HTTP HEAD, thử Regex và kiểm tra proxy.
- **Giao diện WebView2 (`ui/index.html`, `ui/app.js`, `ui/monitor.js`, `ui/settings.js`, `ui/remote.js`, `ui/server.js`, `ui/tools.js`, `ui/*.css`):** SPA thuần JS kéo `snapshot` mỗi 700ms, biểu đồ tốc độ 60s, bảng khối tải, kéo thả sắp xếp, quy tắc theo trang lưu `localStorage` và tùy biến bản dịch JSON.
- **Tiện ích trình duyệt (`extension/manifest.json`, `extension/background.js`, `extension/capture.js`, `extension/collect.js`, `extension/media.js`, `extension/popup.*`):** Tiện ích MV3 quét DOM + Resource Timing, menu chuột phải, tự bắt `downloads.onCreated` gửi chờ duyệt (tùy chọn tạm dừng bản gốc) và nút nổi trên video đọc biến thể HLS/DASH cơ bản.

## 2. Vấn đề và điểm yếu cụ thể trong mã nguồn

1. **Nhồi nhét "Chia sẻ tệp HTTP" chung với hộp thư duyệt link trình duyệt (`src/server.rs:55-75`, `src/server.rs:192-246`, `ui/server.js:35-49`, `ui/settings.js:126`):** Người dùng cài tiện ích Chrome Native Messaging lại phải mở mục **Chia sẻ tệp** mới thấy danh sách **Yêu cầu từ Chrome** để bấm duyệt; hai khái niệm (phát tệp nội bộ qua HTTP và nhận tác vụ từ trình duyệt) bị trói vào cùng một hộp thoại gây khó hiểu nghiêm trọng.
2. **Bốn chế độ tải HTTP chồng chéo, đẩy gánh nặng kỹ thuật cho người dùng (`ui/app.js:385-391`, `ui/settings.js:56-61`, `src/queue.rs:475-493`):** Người dùng phải tự chọn giữa `Tự nhận diện`, `HTTP 1 luồng`, `HTTP đa luồng thích ứng` (`ureq`) và `HTTP phân đoạn · aria2` (`multi`), trong khi `multi` không nhận custom headers (`src/queue.rs:491-493`) và không có bảng theo dõi khối tải (`ui/monitor.js:157`).
3. **Luồng bắt link trình duyệt thiếu ngữ cảnh phiên, dễ tải kép hoặc bỏ kẹt tệp (`extension/background.js:12-38`, `src/native.rs:14-19`, `src/native.rs:106-112`):** `Request` chỉ nhận `{url, stream}` (từ chối mọi trường khác do `deny_unknown_fields`), không truyền Cookie/Referer/User-Agent/tên tệp từ trình duyệt; hộp thư cứng 32 mục dễ đầy; tiện ích không hủy bản tải gốc của trình duyệt nên hoặc tải trùng cả hai nơi, hoặc để bản tải Chrome bị `pause` treo vĩnh viễn nếu người dùng bấm "Từ chối".
4. **Vứt bỏ dữ liệu đã tải ở các luồng phụ khi tạm dừng, lỗi mạng hoặc crash (`src/transfer.rs:372-375`, `src/transfer.rs:451-464`):** Khi đang chia nhiều khối mà dừng/lỗi, mã gọi `file.set_len(prefix)` cắt cụt tệp `.part` về đúng phần liên tục của khối đầu tiên (`blocks[0].written`), làm mất sạch dữ liệu các luồng 2..16; tệ hơn, lúc chia khối `validator` bị xóa rỗng (`src/transfer.rs:374`) nên nếu ứng dụng tắt đột ngột, lần mở sau phải tải lại từ byte 0.
5. **Đặt tên tệp và phân loại thư mục sai với URL động (`src/queue.rs:461-489`, `src/transfer.rs:280-315`, `src/organize.rs:5-27`):** Tên tệp và loại luồng (`.m3u8`/`.mpd`/`.torrent`) chỉ đoán từ chuỗi đường dẫn URL gốc trước khi kết nối; `http()` không đọc header `Content-Disposition` hay URL sau redirect, còn `organize::classify` chỉ chạy một lần lúc thêm tác vụ với 5 thư mục cố định và dùng `rsplit_once('.')`.
6. **Chống tải trùng (`dedupe`) và giới hạn theo host (`per_host`) hời hợt (`src/queue.rs:505-534`, `src/queue.rs:575-616`):** `dedupe` chỉ so chuỗi `old.source == j.source` trên các tác vụ chưa xong, bỏ qua hoàn toàn các tác vụ đã `done` hoặc tệp đã nằm sẵn trên đĩa (tự động đổi tên âm thầm thành `file (1).ext` tại `src/queue.rs:519-534`); `per_host` chỉ xét host của URL gốc, bỏ qua mirror và redirect.
7. **Lịch tải một chiều và điều tiết băng thông tổng cứng nhắc (`src/queue.rs:171-189`, `src/queue.rs:384-387`, `src/queue.rs:568-630`):** Lịch hàng đợi chỉ ngăn mở tác vụ mới chứ không tự tạm dừng tác vụ đang chạy khi hết giờ và không đổi được giới hạn tốc độ theo giờ; người dùng bị cấm sửa `global_limit` khi có `aria2`/`curl`/`rclone` đang chạy và hạn mức engine ngoài bị chia cứng `global / slots` từ lúc khởi chạy.
8. **Cấu hình bị xé lẻ giữa Rust JSON và `localStorage` của WebView (`ui/app.js:463-475`, `ui/settings.js:158-162`, `ui/remote.js:61-70`):** Quy tắc theo trang (`localStorage.rules`), ngôn ngữ và chủ đề nằm trong WebView2 nên mọi liên kết duyệt từ Chrome Native (`src/native.rs:197-206`) hoặc HTTP server (`src/server.rs:64-71`) đi thẳng vào Rust đều **bỏ qua Quy tắc theo trang**, đồng thời cản trở sao lưu cấu hình và chế độ Portable.
9. **Header xác thực mất trắng sau khi mở lại và làm giảm tốc độ (`src/queue.rs:75`, `src/queue.rs:351-354`, `src/transfer.rs:245-247`, `src/transfer.rs:361`):** Tác vụ có Cookie/Header riêng bị tắt tự động chuyển hướng (`max_redirects(0)`), ép chạy 1 kết nối duy nhất và bị xóa header khi thoát app (bắt nhập tay lại mới cho tiếp tục tải ở `src/queue.rs:649-650`).
10. **Hiệu năng đồng bộ UI kém, rò rỉ tệp `.part` và hạn chế khi sửa tác vụ (`src/main.rs:18-20`, `src/main.rs:72-96`, `src/queue.rs:658-660`, `ui/app.js:295-320`, `ui/app.js:701`):** UI gọi `snapshot` clone toàn bộ `Queue` + `JSON.stringify` mỗi 700ms; xóa tác vụ không dọn tệp tạm `.fluxdown-{id}-{token}.part` trên đĩa và không có tùy chọn xóa kèm tệp đích; sửa URL (`edit`) xóa luôn `validator` khiến tính năng thay link hết hạn phải tải lại từ đầu.

## 3. Đề xuất cải tổ chức năng

### 3.1. BỎ HOẶC GỘP

- **[P1 | S] Tách kênh nhận link trình duyệt khỏi "Chia sẻ tệp HTTP"** *(Tham khảo: IDM, AB Download Manager)*
  - **Mô tả:** Bỏ danh sách duyệt link trình duyệt khỏi hộp thoại "Chia sẻ tệp", chuyển thành hộp thoại xác nhận tải bật lên trực tiếp (hoặc chế độ tự tải ngay) và đẩy tính năng chia sẻ tệp HTTP LAN thành tiện ích phụ tùy chọn.
  - **Lý do:** Xóa bỏ điểm gây lú lẫn lớn nhất hiện nay khi người dùng phải vào mục chia sẻ tệp cục bộ chỉ để nhận link tải từ Chrome.
- **[P2 | S] Loại bỏ các công cụ lập trình viên rời rạc trong mục "Công cụ"** *(Tham khảo: Motrix, AB Download Manager — rút kinh nghiệm sự ôm đồm của FileCentipede)*
  - **Mô tả:** Bỏ các công cụ `URI encode/decode`, `Base64`, `Regex tester`, `Trích xuất/thử proxy` và `Biên dịch UI JSON` khỏi `ui/tools.js`, đồng thời gộp tính năng tính Hash và Mux/Remux trực tiếp vào luồng hoàn tất của tác vụ tải.
  - **Lý do:** Giữ giao diện tinh gọn đúng bản chất trình quản lý tải xuống thay vì nhồi nhét tiện ích dev ít ai dùng.
- **[P1 | M] Gộp 4 chế độ tải HTTP thành một engine HTTP thông minh duy nhất** *(Tham khảo: IDM, Free Download Manager)*
  - **Mô tả:** Hợp nhất `Tự nhận diện`, `HTTP 1 luồng`, `HTTP thích ứng` và `HTTP · aria2` thành một chế độ HTTP(S) mặc định tự thương lượng phân đoạn, chỉ gọi `aria2c` cho BitTorrent/Magnet/Metalink.
  - **Lý do:** Người dùng phổ thông không cần biết sự khác biệt nội bộ giữa `ureq` và `aria2c`, đồng thời thống nhất được hỗ trợ header riêng, proxy và hiển thị khối tải.

### 3.2. THÊM

- **[P1 | S] Theo dõi bộ nhớ tạm thông minh (Clipboard Monitor)** *(Tham khảo: IDM, Motrix, ADM)*
  - **Mô tả:** Tự động phát hiện một hoặc nhiều URL/Magnet được sao chép vào clipboard Windows (lọc theo đuôi tệp và danh sách miền bỏ qua) để mở sẵn biểu mẫu thêm tải xuống.
  - **Lý do:** Tăng tốc thao tác bắt link từ mọi ứng dụng chat, tài liệu và trình duyệt chưa cài tiện ích mà không cần mở app bấm `Ctrl+N`.
- **[P1 | M] Làm mới liên kết hết hạn giữ nguyên tiến độ (Refresh Download Address)** *(Tham khảo: IDM, AB Download Manager)*
  - **Mô tả:** Bổ sung thao tác "Cập nhật địa chỉ tải" cho tác vụ bị lỗi `401/403/410` (nhập URL mới hoặc chờ bắt lại liên kết cùng tệp từ trình duyệt) và xác minh kích thước/biên byte để nối tiếp tệp `.part` thay vì xóa `validator` tải lại từ đầu.
  - **Lý do:** Cứu các tệp dung lượng lớn tải từ dịch vụ lưu trữ dùng signed URL ngắn hạn (Google Drive, S3, Fshare, OneDrive).
- **[P2 | S] Tải lô theo mẫu ký tự và dải số (Batch Wildcard Download)** *(Tham khảo: IDM, AB Download Manager)*
  - **Mô tả:** Cho phép nhập mẫu URL dạng `https://example.com/file[001-100].jpg` hoặc `[a-z]` với bước nhảy, độ dài đệm số `0` và bảng xem trước danh sách tệp trước khi đẩy vào hàng đợi.
  - **Lý do:** Giải quyết nhu cầu tải bộ ảnh, tài liệu đánh số thứ tự hoặc phân mảnh archive nhanh chóng không cần công cụ quét ngoài.
- **[P2 | S] Kiểm tra Checksum tự động sau khi hoàn tất** *(Tham khảo: JDownloader, Persepolis)*
  - **Mô tả:** Thêm ô nhập mã băm kỳ vọng (`MD5`, `SHA-1`, `SHA-256` hoặc tự đọc tệp `.sha256`/`.md5`) ngay trong chi tiết tác vụ để tự động kiểm tra toàn vẹn sau khi ghi đĩa và gắn cảnh báo nếu sai khớp.
  - **Lý do:** Tận dụng sẵn logic băm trong `src/tools.rs` vào đúng chỗ người dùng cần nhất khi tải ISO, phần mềm và bản cài đặt.
- **[P3 | M] Tự động giải nén sau khi tải xong (Auto-Extract)** *(Tham khảo: JDownloader)*
  - **Mô tả:** Cung cấp tùy chọn tự giải nén các tệp `.zip`, `.7z`, `.rar`, `.tar.gz` sau khi tải hoàn tất (hỗ trợ danh sách mật khẩu thử tự động và tùy chọn xóa tệp nén gốc khi giải nén thành công).
  - **Lý do:** Tự động hóa trọn vẹn quy trình tải kho lưu trữ chia nhỏ hoặc tệp nén dung lượng lớn.
- **[P2 | S] Chế độ yên lặng / Không làm phiền (Silent / Focus Mode)** *(Tham khảo: IDM, Free Download Manager)*
  - **Mô tả:** Thêm công tắc "Chế độ yên lặng" (trên giao diện, khay hệ thống và tự kích hoạt khi có ứng dụng toàn màn hình) để tự duyệt tải vào thư mục mặc định, tắt popup/âm báo và tùy chọn hạ băng thông.
  - **Lý do:** Tránh làm gián đoạn người dùng khi đang họp trực tuyến, thuyết trình hoặc chơi game.
- **[P2 | M] Quản lý đăng nhập trang & lưu Header xác thực an toàn (Site Logins)** *(Tham khảo: IDM, JDownloader)*
  - **Mô tả:** Cho phép lưu thông tin đăng nhập HTTP Basic/Digest hoặc hồ sơ Cookie/Header theo tên miền được mã hóa bằng Windows DPAPI (`CryptProtectData`), đồng thời hỗ trợ gửi lại xác thực an toàn qua redirect cùng miền và đa kết nối.
  - **Lý do:** Khắc phục triệt để hạn chế mất trắng header sau khi khởi động lại app và lỗi rớt tốc độ về 1 luồng hiện tại.
- **[P2 | S] Xuất / Nhập danh sách tải và sao lưu cấu hình** *(Tham khảo: IDM, Free Download Manager, JDownloader)*
  - **Mô tả:** Hỗ trợ xuất/nhập danh sách tác vụ ra tệp `.txt`, `.ef2` (định dạng IDM có kèm Referer/Cookie) hoặc `.json`, cũng như xuất/nhập trọn bộ cài đặt và quy tắc theo trang.
  - **Lý do:** Dễ dàng di chuyển hàng đợi sang máy khác, chia sẻ danh sách liên kết và khôi phục thiết lập.
- **[P2 | S] Chế độ di động thực thụ (True Portable Mode)** *(Tham khảo: Free Download Manager, FileCentipede)*
  - **Mô tả:** Tự kích hoạt chế độ Portable khi có thư mục `data/` cạnh tệp `.exe`, gom toàn bộ `queue.json`, `desktop.json`, quy tắc trang và `rclone.conf` vào thư mục này thay vì `%LOCALAPPDATA%`, Registry hay `localStorage`.
  - **Lý do:** Hiện tại `portable.ps1` đóng gói dạng `.zip` chạy ngay nhưng dữ liệu vẫn rải rác trong máy chủ Windows và mất sạch quy tắc khi mang USB sang máy khác.

### 3.3. CẢI THIỆN

- **[P1 | M] Bắt link trình duyệt thông minh theo kích thước, MIME, domain và ngữ cảnh phiên** *(Tham khảo: IDM, AB Download Manager, Free Download Manager)*
  - **Mô tả:** Nâng cấp tiện ích và Native Messaging để truyền kèm Cookie/Referer/User-Agent/tên tệp/dung lượng, lọc theo kích thước tối thiểu (ví dụ bỏ qua tệp < 1 MB) + MIME thực tế + phím giữ tạm tắt bắt link, hủy sạch bản tải gốc của trình duyệt khi SDM tiếp nhận và tự trả lại cho trình duyệt nếu app đang tắt.
  - **Lý do:** Chấm dứt tình trạng tải trùng hai nơi, kẹt bản tải `paused` trong Chrome, nghẽn hộp thư 32 mục và lỗi `403` khi tải link cần phiên đăng nhập.
- **[P1 | S] Tự phân loại thư mục tùy biến & lấy tên tệp chuẩn từ phản hồi HTTP** *(Tham khảo: IDM, Free Download Manager, ADM)*
  - **Mô tả:** Đọc tên tệp từ `Content-Disposition` và URL cuối sau redirect ngay ở phản hồi đầu tiên rồi mới áp dụng bộ quy tắc phân loại thư mục cho phép người dùng tự thêm/sửa nhóm đuôi tệp, MIME và thư mục đích theo từng domain.
  - **Lý do:** Xử lý đúng các liên kết tải động (`/download?id=...`), đuôi kép `.tar.gz` và nhu cầu lưu tệp sang nhiều ổ đĩa khác nhau.
- **[P1 | S] Chống tải trùng đa tầng trên cả lịch sử đã hoàn tất và ổ đĩa** *(Tham khảo: IDM, JDownloader)*
  - **Mô tả:** Chuẩn hóa URL và đối chiếu với cả tác vụ đang chờ, lịch sử `done` lẫn tệp tồn tại trên đĩa (kèm kích thước/ETag), hiển thị lựa chọn rõ ràng: *Mở tệp đã có*, *Nối tiếp*, *Ghi đè* hoặc *Lưu bản sao đánh số*.
  - **Lý do:** Ngăn việc vô tình tải lại tệp nhiều GB đã tải xong trước đó chỉ vì `dedupe` hiện tại bỏ qua trạng thái `done`.
- **[P2 | M] Lịch tải hai chiều kết hợp giới hạn tốc độ theo khung giờ** *(Tham khảo: Persepolis, AB Download Manager, Free Download Manager, ADM)*
  - **Mô tả:** Bổ sung tùy chọn tự động tạm dừng các tác vụ trong hàng đợi ngay khi ra khỏi khung giờ cho phép, kèm lịch chuyển đổi cấu hình băng thông tự động theo giờ (ví dụ giờ hành chính giới hạn 2 MB/s, ban đêm không giới hạn).
  - **Lý do:** Lịch tải hiện chỉ chặn lúc bắt đầu nên một tệp lớn bắt đầu lúc 07:59 vẫn chiếm hết băng thông suốt giờ làm việc.
- **[P1 | S] Thông báo Windows Toast tương tác & quản lý dọn dẹp tệp trên đĩa** *(Tham khảo: ADM, Free Download Manager, Motrix)*
  - **Mô tả:** Nâng cấp thông báo hoàn tất/lỗi lên Windows Toast có nút bấm nhanh (*Mở tệp*, *Mở thư mục*, *Thử lại*), tự động xóa sạch rác `.fluxdown-*.part` khi hủy tác vụ và thêm hộp kiểm "Xóa luôn tệp đã tải trên ổ đĩa" khi xóa mục.
  - **Lý do:** Tránh tích tụ hàng chục GB tệp `.part` mồ côi ẩn trong thư mục tải và giảm thao tác mở cửa sổ chính sau khi tải xong.

### 3.4. NÂNG CẤP

- **[P1 | M] Phục hồi sau crash & lưu bền vững tiến độ mọi khối tải (Crash-Safe Chunk Resume)** *(Tham khảo: IDM, JDownloader, ADM)*
  - **Mô tả:** Ghi định kỳ bản đồ vùng byte (`start`, `written`, `end`) và `ETag`/`Last-Modified` ra tệp metadata `.part.json` cạnh tệp `.part` để khi tạm dừng, mất điện hay crash đều khôi phục tiếp tục từ tất cả các khối 1..16 thay vì cắt bỏ về khối đầu tiên.
  - **Lý do:** Bảo toàn 100% băng thông đã tải ở chế độ đa luồng và loại bỏ điểm yếu mất dữ liệu lớn nhất của engine HTTP hiện tại.
- **[P2 | L] Bắt và tự động ghép video/âm thanh phân luồng trên web (DASH/HLS Pipeline)** *(Tham khảo: IDM, FileCentipede, JDownloader)*
  - **Mô tả:** Nâng cấp `extension/media.js` và backend FFmpeg để đọc đầy đủ cả DASH `SegmentTemplate`/tách rời track hình + tiếng, truyền headers/cookies của tab sang FFmpeg và tự tải song song + mux thành một tệp `.mp4`/`.mkv` hoàn chỉnh kèm tiến độ % thực theo thời lượng.
  - **Lý do:** Hiện tại bảng video không chọn được track DASH phân đoạn, không truyền cookie và bắt người dùng tải rời hình/tiếng rồi vào Công cụ ghép thủ công.
- **[P2 | L] Điều khiển `aria2c` qua JSON-RPC, chuyển Site Rules về Rust & đẩy sự kiện Tauri** *(Tham khảo: Motrix, Free Download Manager)*
  - **Mô tả:** Chuyển toàn bộ Quy tắc theo trang vào `queue.json` ở tầng Rust, thay cơ chế gọi rời từng tiến trình `aria2c` bằng daemon JSON-RPC cục bộ (hỗ trợ chọn từng tệp con trong `.torrent` và đổi giới hạn tốc độ tổng tức thời) và dùng Tauri Events đẩy bản cập nhật delta thay cho vòng lặp `snapshot` 700ms.
  - **Lý do:** Thống nhất quy tắc cho mọi nguồn thêm link, bỏ rào cản bắt dừng tác vụ ngoài khi chỉnh băng thông và giữ UI mượt ngay cả khi danh sách có hàng nghìn mục.

## 4. 10 việc nên làm tiếp theo (theo thứ tự ưu tiên)

1. **Chuyển Quy tắc theo trang (`Site Rules`) từ `localStorage` sang backend Rust (`queue.json`)** để áp dụng thống nhất cho cả thêm thủ công, CLI lẫn trình duyệt, đồng thời chuẩn bị nền tảng cho chế độ Portable.
2. **Tách hộp thư trình duyệt khỏi "Chia sẻ tệp HTTP"**, biến luồng nhận link từ tiện ích thành hộp thoại "Thêm tải xuống" bật lên ngay (hoặc tự vào hàng đợi khi bật chế độ yên lặng).
3. **Nâng cấp giao thức Native Messaging & tiện ích trình duyệt** để truyền kèm Referer/Cookie/User-Agent/tên tệp/kích thước, lọc theo kích thước tối thiểu + MIME và tự hủy bản tải gốc của trình duyệt khi ứng dụng đã nhận tác vụ.
4. **Triển khai tệp sidecar `.part.json` lưu trạng thái từng khối tải (`Block`)** để giữ nguyên toàn bộ dữ liệu đa luồng khi tạm dừng, lỗi mạng hoặc phục hồi sau crash.
5. **Đọc `Content-Disposition` và URL cuối sau redirect trong `src/transfer.rs`**, cập nhật tên tệp chuẩn trước khi ghi đích và cho phép tùy biến bảng thư mục tự phân loại.
6. **Gộp các chế độ HTTP trên UI thành một chế độ HTTP thông minh** và bổ sung dọn rác `.fluxdown-*.part` tự động kèm tùy chọn "Xóa kèm tệp trên đĩa".
7. **Bổ sung tính năng "Cập nhật địa chỉ tải" (Refresh Link)** giữ nguyên tiến độ `.part` cho các liên kết hết hạn token và nâng cấp **Chống tải trùng (`dedupe`)** kiểm tra cả lịch sử `done` lẫn tệp trên đĩa.
8. **Thêm Clipboard Monitor và Kiểm tra Checksum tự động (MD5/SHA-1/SHA-256)** ngay trong biểu mẫu thêm/chi tiết tác vụ, đồng thời lược bỏ các tiện ích lập trình viên thừa trong mục Công cụ.
9. **Mở rộng Lịch tải hai chiều & Giới hạn băng thông theo giờ** (tự tạm dừng khi hết khung giờ, tự chuyển cấu hình tốc độ ngày/đêm) kèm **Chế độ yên lặng** và **Windows Toast tương tác**.
10. **Nâng cấp `aria2c` lên chế độ JSON-RPC và pipeline tải + tự ghép video/audio DASH/HLS**, kết hợp chuyển đồng bộ UI từ polling `snapshot` 700ms sang Tauri Events và hoàn thiện **True Portable Mode**.
