# S Download Manager Link Collector

Ở chế độ Chrome Native, danh sách đuôi tại **Cài đặt → Kết nối** trong ứng dụng được ưu tiên nếu không trống. Vẫn phải bật tự bắt tải trong tiện ích; các miền loại trừ và yêu cầu duyệt vẫn áp dụng.

Chrome / Edge: mở chrome://extensions hoặc edge://extensions, bật **Developer mode** → **Load unpacked** → chọn thư mục này. Firefox 140+: about:debugging#/runtime/this-firefox → **Load Temporary Add-on** → chọn manifest.json. Firefox gỡ tiện ích tạm khi khởi động lại.

## Kết nối và bắt link

**Chrome trên Windows (khuyến nghị).** Trong S Download Manager → **Cài đặt → Kết nối**, chọn **Đăng ký**. Trong tiện ích, chọn **Chrome · Native Messaging → Kiểm tra và lưu**. Không cần bật chia sẻ HTTP hay dán URL. Chỉ đăng ký cho người dùng Windows hiện tại. Nếu chuyển thư mục ứng dụng, đăng ký lại; chọn **Gỡ đăng ký** trước khi xóa ứng dụng. Nếu đã nạp bản cũ không có ID cố định, gỡ tiện ích cũ và nạp lại thư mục này (ID mới: `cddendeohfpeakiapfahpcchkfddppjd`).

Duyệt từng yêu cầu tại **Chia sẻ tệp → Yêu cầu từ Chrome**. Hộp thư chứa tối đa 32 URL khác nhau, kể cả khi cửa sổ S Download Manager chưa mở. URL có thể chứa token riêng tư, được lưu dạng văn bản trong `%LOCALAPPDATA%\app.fluxdown.desktop\chrome-inbox.json` cho đến khi duyệt hoặc từ chối. Gỡ đăng ký không xóa yêu cầu đang chờ. Tùy chọn bắt tải ở chế độ Native được lưu trong tiện ích qua các lần mở lại.

**HTTP dự phòng (Chrome, Edge, Firefox).** Mở **Chia sẻ tệp → Bắt đầu chia sẻ** trong S Download Manager (không bật LAN, không cần chọn tệp). Chọn **HTTP · 127.0.0.1** trong tiện ích → dán liên kết riêng → **Kiểm tra và lưu**, cấp quyền localhost. Liên kết và bộ lọc HTTP chỉ dùng trong phiên; cần kết nối lại khi khởi động lại trình duyệt, tải lại tiện ích hoặc đổi phiên chia sẻ. **Ngắt kết nối** xóa thiết lập kết nối và tắt bảng video nhưng không thu hồi quyền đã cấp trong trình duyệt.

- Thủ công: nhấp phải liên kết, ảnh, video hoặc âm thanh → **Gửi tới S Download Manager**. Hoặc chọn nhiều liên kết trong bảng quét → **Gửi để duyệt**. Chỉ gửi HTTP(S). Magnet dùng **Sao chép**.
- Tự động (mặc định tắt): bật **Tự gửi URL tải xuống để duyệt** và cấp quyền tải xuống. Danh sách đuôi tệp phân tách bằng dấu phẩy; để trống để nhận tất cả. Bỏ qua miền nguồn, đích hoặc trang giới thiệu (nếu trình duyệt cung cấp) và miền con tương ứng. Không tự gửi bản tải ẩn danh hoặc do tiện ích khác tạo. Thông tin tên tệp, chuyển hướng, nguồn giới thiệu có thể chưa đủ ở thời điểm bắt đầu tải; bộ lọc không thay thế biện pháp bảo mật.
- **OK** = đã gửi, bản tải trình duyệt vẫn có thể chạy. **II** = đã gửi và tạm dừng bản gốc theo tùy chọn. **!** = chưa xác nhận gửi thành công, kiểm tra phiên chia sẻ và hộp thư. Tiện ích không hủy bản gốc: nếu từ chối, hãy tiếp tục trong trình duyệt; nếu đã tải thành công trong S Download Manager, có thể hủy bản gốc để tránh tải trùng. Tệp nhỏ có thể hoàn tất trước khi tạm dừng.

## Bảng video (tùy chọn)

Bật **Hiện nút tải trên video**, lưu và cấp quyền truy cập trang HTTP(S). Tải lại trang có video. Bảng chỉ đọc danh sách luồng công khai khi người dùng yêu cầu; không gửi cookie, không theo chuyển hướng, có thể bị CORS chặn. Hỗ trợ chọn biến thể HLS hoặc tệp DASH có BaseURL trực tiếp, không tách từng track DASH phân đoạn. Âm thanh và hình ảnh riêng tải thành từng tệp; chọn tự động để gửi manifest gốc. Với manifest thiếu đuôi .m3u8/.mpd hãy dùng Native Messaging. Tắt bảng và lưu để ngừng chèn vào trang.

## Quét tab theo yêu cầu

1. Mở trang web; nếu cần tìm luồng, phát nội dung trước khi bấm biểu tượng S Download Manager.
2. Lọc theo loại hoặc URL. Ô chọn trên cùng chỉ tác động đến mục đang hiển thị. **Sao chép** bao gồm mọi mục đã chọn, kể cả mục ngoài bộ lọc.
3. Dán vào hộp thêm tải xuống của S Download Manager, mỗi URL một dòng. Với manifest không có đuôi .mpd hay .m3u8, chọn chế độ luồng thủ công. Dùng **VI/EN** để đổi ngôn ngữ (sẽ quét lại và bỏ lựa chọn).

Khi không bật bảng video, chỉ đọc DOM và Resource Timing của tab hiện hành và iframe cùng nguồn khi người dùng mở tiện ích hoặc quét lại. Không tự thêm tác vụ hoặc lấy cookie. URL có thể chứa token tạm thời; lưu ý khi bật tự gửi hoặc chia sẻ clipboard. Không thu được mọi URL: trang nội bộ, iframe khác nguồn, tài nguyên đã rời bộ đệm, blob: và luồng DRM có thể không tải được.

**English:** Load this folder unpacked. In S Download Manager → **Settings → Integration**, register the native host for Chrome on Windows and choose **Chrome · Native Messaging → Test and save** in the popup. This persists across restarts. Review up to 32 pending requests under **File sharing**; the local inbox stores URLs in plain text even while the app is closed. Re-register if you move S Download Manager, unregister before deleting it. Alternatively, choose HTTP mode and paste the local sharing link for this session. Automatic download forwarding and inline media controls are opt-in. Reload pages after enabling the controls. Signed URLs may contain secrets; cookies are not sent. Resume paused originals manually if rejected. No automatic cancellation.

Test from the source repository (Node 22+): node extension/collect.test.cjs, node extension/capture.test.cjs, node extension/media.test.cjs and node --check extension/popup.js.
