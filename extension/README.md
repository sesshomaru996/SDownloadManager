# S Download Manager Link Collector

Ở chế độ Chrome Native, danh sách đuôi tại **Cài đặt → Kết nối** trong ứng dụng được ưu tiên nếu không trống. Ngưỡng kích thước áp dụng là mức cao hơn giữa ứng dụng và tiện ích.

Chrome / Edge: mở chrome://extensions hoặc edge://extensions, bật **Developer mode** → **Load unpacked** → chọn thư mục này. Firefox 140+: about:debugging#/runtime/this-firefox → **Load Temporary Add-on** → chọn manifest.firefox.json. Firefox gỡ tiện ích tạm khi khởi động lại.

## Kết nối và bắt link

**Chrome trên Windows (khuyến nghị).** Trong S Download Manager → **Cài đặt → Kết nối**, chọn **Đăng ký**. Trong tiện ích, chọn **Chrome · Native Messaging → Kiểm tra và lưu**. Không cần bật chia sẻ HTTP hay dán URL. Chỉ đăng ký cho người dùng Windows hiện tại. Nếu chuyển thư mục ứng dụng, đăng ký lại; chọn **Gỡ đăng ký** trước khi xóa ứng dụng. Nếu đã nạp bản cũ không có ID cố định, gỡ tiện ích cũ và nạp lại thư mục này (ID mới: `cddendeohfpeakiapfahpcchkfddppjd`).

Duyệt từng yêu cầu tại **Chia sẻ tệp → Yêu cầu từ Chrome**. Hộp thư chứa tối đa 32 URL khác nhau, kể cả khi cửa sổ S Download Manager chưa mở. URL có thể chứa token riêng tư, được lưu dạng văn bản trong `%LOCALAPPDATA%\app.fluxdown.desktop\chrome-inbox.json` cho đến khi duyệt hoặc từ chối. Gỡ đăng ký không xóa yêu cầu đang chờ. Tùy chọn bắt tải ở chế độ Native được lưu trong tiện ích qua các lần mở lại.

**HTTP dự phòng (Chrome, Edge, Firefox).** Mở **Chia sẻ tệp → Bắt đầu chia sẻ** trong S Download Manager (không bật LAN, không cần chọn tệp). Chọn **HTTP · 127.0.0.1** trong tiện ích → dán liên kết riêng → **Kiểm tra và lưu**. Liên kết và bộ lọc HTTP chỉ dùng trong phiên; cần kết nối lại khi khởi động lại trình duyệt, tải lại tiện ích hoặc đổi phiên chia sẻ. **Ngắt kết nối** xóa thiết lập kết nối và tắt bảng video nhưng không thu hồi quyền đã cấp trong trình duyệt.

- Thủ công: nhấp phải liên kết, ảnh, video hoặc âm thanh → **Gửi tới S Download Manager**. Hoặc chọn nhiều liên kết trong bảng quét → **Gửi để duyệt**. Chỉ gửi HTTP(S). Magnet dùng **Sao chép**.
- **Tự bắt tải mặc định bật** khi cài mới, dùng Native. Tiện ích yêu cầu quyền tải xuống, cookie và truy cập trang HTTP(S). Native gửi URL, cookie khả dụng của đích, trang giới thiệu và User-Agent cho ứng dụng cục bộ, kể cả khi gửi thủ công. Khi tự bắt còn gửi tên tệp, kích thước và MIME nếu có. URL và cookie có thể chứa thông tin đăng nhập. HTTP chỉ gửi URL.
- Trong **Cài đặt**, nhập đuôi cách nhau bằng dấu phẩy (trống = tất cả), miền loại trừ (gồm miền con của nguồn, đích và trang giới thiệu) và kích thước tối thiểu theo KB (0 = không giới hạn). Khi chưa biết kích thước vẫn bắt; thiếu tên thì dùng đường dẫn URL. Bỏ qua tải ẩn danh và tải do tiện ích tạo.
- **OK**: ứng dụng đã nhận. Với bản tự bắt, tiện ích hủy tải và xóa mục khỏi lịch sử trình duyệt ngay khi nhận xác nhận (HTTP: 202), không đợi duyệt. Tệp đã tải xong trước đó có thể vẫn còn trên đĩa. **!**: kiểm tra kết nối và lịch sử tải. Nếu chưa được xác nhận, bản gốc tiếp tục chạy.
- Chọn **Tải bằng trình duyệt** trong ứng dụng để tải lại. Khi Native trả về bypass, tiện ích để trình duyệt tải và bỏ qua URL đó trong 2 phút. Với HTTP, hãy tạm tắt bắt tải trước khi thử lại.
- Bấm **Tạm dừng bắt tải 10 phút** trong popup (bấm lại để tiếp tục), hoặc nhấp phải biểu tượng tiện ích → **Tắt/Bật bắt tải tự động**. Vẫn có thể gửi thủ công.

## Bảng video (tùy chọn)

Bật **Hiện nút tải trên video**, lưu và cấp quyền truy cập trang HTTP(S). Tải lại trang có video. Bảng chỉ đọc danh sách luồng công khai khi người dùng yêu cầu; không gửi cookie, không theo chuyển hướng, có thể bị CORS chặn. Hỗ trợ chọn biến thể HLS hoặc tệp DASH có BaseURL trực tiếp, không tách từng track DASH phân đoạn. Âm thanh và hình ảnh riêng tải thành từng tệp; chọn tự động để gửi manifest gốc. Với manifest thiếu đuôi .m3u8/.mpd hãy dùng Native Messaging. Tắt bảng và lưu để ngừng chèn vào trang.

## Quét tab theo yêu cầu

1. Mở trang web; nếu cần tìm luồng, phát nội dung trước khi bấm biểu tượng S Download Manager.
2. Lọc theo loại hoặc URL. Ô chọn trên cùng chỉ tác động đến mục đang hiển thị. **Sao chép** bao gồm mọi mục đã chọn, kể cả mục ngoài bộ lọc.
3. Dán vào hộp thêm tải xuống của S Download Manager, mỗi URL một dòng. Với manifest không có đuôi .mpd hay .m3u8, chọn chế độ luồng thủ công. Dùng **VI/EN** để đổi ngôn ngữ (sẽ quét lại và bỏ lựa chọn).

Khi không bật bảng video, chỉ đọc DOM và Resource Timing của tab hiện hành và iframe cùng nguồn khi người dùng mở tiện ích hoặc quét lại. Thao tác quét không lấy cookie. URL có thể chứa token tạm thời; lưu ý khi bật tự gửi hoặc chia sẻ clipboard. Không thu được mọi URL: trang nội bộ, iframe khác nguồn, tài nguyên đã rời bộ đệm, blob: và luồng DRM có thể không tải được.

**English:** Load this folder unpacked. In S Download Manager → **Settings → Integration**, register the native host for Chrome on Windows and choose **Chrome · Native Messaging → Test and save** in the popup. This persists across restarts. Review up to 32 pending requests under **File sharing**; the local inbox stores URLs in plain text even while the app is closed. Re-register if you move S Download Manager, unregister before deleting it. Alternatively, choose HTTP mode and paste the local sharing link for this session. Automatic capture is on by default. Native sends available cookies, referrer and User-Agent with links; HTTP sends only the URL. After acceptance (HTTP 202), the extension cancels the original download and removes its history entry. Without confirmation it leaves the download running. Choose **Download with browser** in the app to retry; Native bypass lasts two minutes. Use **Pause capture for 10 minutes** in the popup or right-click the extension icon to toggle capture. Inline media controls remain opt-in.

Test from the source repository (Node 22+): node extension/collect.test.cjs, node extension/capture.test.cjs, node extension/media.test.cjs and node --check extension/popup.js.
