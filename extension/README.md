# FluxDown Link Collector

Gửi trực tiếp URL HTTP(S): mở **Chia sẻ tệp** trong FluxDown → **Bắt đầu chia sẻ** (không bật LAN, không cần chọn tệp). Dán liên kết riêng vào mục **FluxDown · HTTP** của tiện ích, chọn liên kết, bấm **Gửi để duyệt** và cấp quyền localhost khi được hỏi. Quay lại FluxDown duyệt từng yêu cầu. Không lưu liên kết phiên. Magnet vẫn dùng Sao chép.

Chrome / Edge: mở chrome://extensions hoặc edge://extensions, bật **Developer mode** → **Load unpacked** → chọn thư mục này. Firefox 140+: about:debugging#/runtime/this-firefox → **Load Temporary Add-on** → chọn manifest.json. Firefox gỡ tiện ích tạm khi khởi động lại.

1. Mở trang web; nếu cần tìm luồng, phát nội dung trước khi bấm biểu tượng FluxDown.
2. Lọc theo loại hoặc URL. Ô chọn trên cùng chỉ tác động đến mục đang hiển thị. **Sao chép** bao gồm mọi mục đã chọn, kể cả mục ngoài bộ lọc.
3. Dán vào hộp thêm tải xuống của FluxDown, mỗi URL một dòng. Với manifest không có đuôi .mpd hay .m3u8, chọn chế độ luồng thủ công. Dùng **VI/EN** để đổi ngôn ngữ (sẽ quét lại và bỏ lựa chọn).

Chỉ đọc DOM và Resource Timing của tab hiện hành và iframe cùng nguồn khi người dùng mở tiện ích hoặc quét lại. Không theo dõi nền, không tự thêm tác vụ hoặc lấy cookie. URL có thể chứa token tạm thời; lưu ý khi chia sẻ clipboard. Không thu được mọi URL: trang nội bộ, iframe khác nguồn, tài nguyên đã rời bộ đệm, blob: và luồng DRM có thể không tải được.

**English:** Load this folder unpacked in Chrome/Edge developer mode or load the manifest temporarily via Firefox debugging. Open the popup after playback starts. Select links and copy the newline list into FluxDown. Selection persists across filters; switching languages resets it. Extensionless manifests require manual stream mode. On-demand page and resource scanning only, no background interception or cookie transfer. Review signed URLs before sharing clipboard contents.

Test: node extension/collect.test.cjs (Node 22+) and node --check extension/popup.js.
