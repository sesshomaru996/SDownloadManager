# S Download Manager nên học gì từ các trình tải khác?

Đối chiếu tài liệu công khai của từng sản phẩm, không phải thử nghiệm tốc độ hay đánh giá mã nguồn. Cột cuối là **đề xuất thiết kế**, không phải danh sách tính năng đã phát hành.

| Nguồn | Điểm đáng học | Áp dụng cho S Download Manager |
|---|---|---|
| [IDM · Options](https://www.internetdownloadmanager.com/support/using_idm/options.html) | Chọn đuôi tệp cần bắt, loại trừ địa chỉ, đặt số kết nối riêng cho từng máy chủ. | Tách bộ lọc bắt link ở Chrome khỏi quy tắc tải trong app. Cho phép giảm số kết nối với máy chủ hay giới hạn yêu cầu. |
| [AB Download Manager](https://github.com/amir1376/ab-download-manager/blob/master/README.md) và [tiện ích chính thức](https://github.com/amir1376/ab-download-manager-browser-integration/blob/master/README.md) | Menu chuột phải, bắt tải tự động, chọn liên kết trong vùng bôi đen; hàng đợi và lịch tải. | Một link dùng chuột phải; nhiều link cho xem trước, bỏ trùng và chọn theo nhóm. Bắt tự động là tùy chọn riêng. |
| [File Centipede · ảnh giao diện và lịch sử tính năng](https://github.com/filecxx/FileCentipede/blob/d329bd2f00ebb0051983573d687bca667ada2b3f/README.md) | Thêm kết nối ngay trong trình duyệt tệp, quy tắc theo trang, bảng riêng cho âm thanh và video. | Đặt “Thêm máy chủ” cạnh danh sách kết nối; chỉ hiện trường cần cho giao thức đã chọn. Phân biệt manifest với tệp media và các đoạn nhỏ khi quét tab. |
| [Free Download Manager · Core features](https://www.freedownloadmanager.org/features.htm) | Điều tiết lưu lượng, sắp xếp tệp và hẹn giờ. | Cho chọn nhanh cấu hình tải nhẹ khi họp và tải bình thường; hiển thị rõ giới hạn áp dụng cho từng tệp hay toàn hàng đợi. |

## Thứ tự nâng cấp đề xuất

1. **Không làm mất lượt tải.** Với [Chrome Downloads API](https://developer.chrome.com/docs/extensions/reference/api/downloads), sự kiện tạo lượt tải không đảm bảo app tải lại được URL. Khi app tắt, phiên hết hạn hoặc kết nối lỗi, để Chrome tiếp tục. Phân biệt “đã gửi để duyệt” với “đã bắt đầu tải”. Không tự chuyển cookie, không ghi URL có token vào nhật ký.
2. **Làm rõ cài đặt.** Tách số tác vụ đồng thời khỏi số kết nối mỗi tệp. Ví dụ, ba tệp cùng máy chủ, mỗi tệp tám kết nối, có thể tạo tới 24 kết nối. Ưu tiên lựa chọn thủ công của tác vụ, sau đó quy tắc máy chủ, cuối cùng mới đến mặc định. Giữ được giá trị 0 khi người dùng chủ động chọn không giới hạn.
3. **Hẹn giờ và giới hạn tổng.** Bắt đầu bằng khung giờ cho hàng đợi, không tự đánh thức hay tắt máy. Kiểm thử khi máy ngủ qua giờ bắt đầu và khi người dùng đã chủ động tạm dừng. Chỉ gọi là giới hạn toàn cục nếu đo được tổng lưu lượng cả khi chạy nhiều engine khác nhau.
