# yt-rs

[Aeri (ytm-rs)](https://github.com/grapedjuice/ytm-rs) là app viết bằng Rust, chỉ dùng được với YouTube Music. Mình muốn xem cả YouTube trong một app như vậy nên fork về, thêm phần tìm và xem video. Phần nghe nhạc cơ bản của Aeri vẫn dùng được. Mình bỏ bớt những thứ không cần cho nhẹ máy, gồm lời bài hát, tải nhạc về máy, equalizer, Discord, Last.fm, điều khiển từ xa, nghe chung, Chromecast với AirPlay, chuyển playlist Spotify, Recap, nhận diện bài hát, tách giọng để hát theo và tự cập nhật.

![Trang xem video](docs/yt-rs/xem.jpg)

## Dùng thế nào

App mở ra ở trang YouTube. Gõ vào ô tìm kiếm để tìm video, hoặc dán luôn link video, kênh hay playlist vào đó.

Đưa chuột vào video sẽ hiện thanh điều khiển xếp giống trên youtube.com. Bên trái là phát, âm lượng và thời gian. Bên phải là công tắc tự động phát, phụ đề, bánh răng, cửa sổ nổi, chế độ rạp và toàn màn hình (nhấn F hay bấm đúp cũng được, Esc để thoát). Bấm bánh răng thì chỉnh được bản âm thanh nếu video có lồng tiếng, phụ đề, hẹn giờ ngủ, tốc độ từ 0,5 tới 2 lần và chất lượng. Trên Mac có phần cứng giải mã VP9 (mình thử trên M1 Pro) thì chọn được tới 4K, máy khác cao nhất 1080p. Rê chuột trên thanh tua sẽ thấy ảnh nhỏ của đoạn đó.

Nếu video có sẵn phụ đề nhiều thứ tiếng thì bật được hai thứ tiếng một lúc, dòng nọ dưới dòng kia. Link và mốc thời gian trong phần mô tả đều bấm được, video liên quan với bình luận nằm ngay trên trang xem, và khi hết video app tự phát cái tiếp theo.

Video có chương thì cột bên phải có thêm tab Chapters, bấm vào chương nào là nhảy tới đó, còn thanh tua thì chia thành từng đoạn theo chương. Phím tắt giống YouTube, J và L tua 10 giây, K dừng hoặc phát, C bật tắt phụ đề, M tắt tiếng, T vào chế độ rạp.

Kết quả tìm kiếm lọc được theo loại, ngày tải lên và độ dài. Trang kênh có video, Shorts, buổi phát trực tiếp cũ và danh sách phát.

Muốn có đề xuất riêng, kênh đăng ký, video đã xem và Xem sau thì bấm **Sign in** ở thanh bên. Gặp lỗi thì mở issue giúp mình.

![Kết quả tìm kiếm](docs/yt-rs/tim-kiem.jpg)

## Cài trên macOS

Cần Command Line Tools (`xcode-select --install`) và Rust (`brew install rust`).

```sh
git clone https://github.com/phamkhanhminhman97/yt-rs.git
cd yt-rs
cargo build --release --locked
sh macos/bundle.sh target/release/ytm-rs 0.5.0 target/release
ditto target/release/yt-rs.app /Applications/yt-rs.app
```

Trên M1 Pro build hết khoảng 6 phút. Lần sau cập nhật thì `git pull` rồi chạy lại ba lệnh cuối. Aeri có bản cho Windows và Linux, riêng yt-rs mới chạy thử trên macOS.

## Chỗ còn thiếu

Livestream chưa phát được, trang xem chỉ có nút mở nó bằng trình duyệt. Trên Mac, hình được giải mã bằng phần cứng của máy, còn mã cho Windows và Linux vẫn giải mã bằng CPU. Video giới hạn tuổi phải đăng nhập mới có cửa xem, và phần này mình chưa thử.

App lấy dữ liệu qua API nội bộ của YouTube, không phải app chính thức, nên YouTube đổi gì đó là có thể hỏng cho tới khi có bản sửa.

## Mã nguồn

Ai muốn đọc hay sửa mã thì xem [YT-RS.md](YT-RS.md), trong đó có bản đồ mã, lệnh kiểm tra và cách kéo bản vá từ Aeri. App gửi dữ liệu đi đâu thì Aeri đã ghi trong [PRIVACY.md](PRIVACY.md), trong đó có cả mấy phần yt-rs không còn.

Phần lớn mã là của [Aeri và những người đóng góp](https://github.com/grapedjuice/ytm-rs), họ cũng có [danh sách các dự án đã dùng](https://github.com/grapedjuice/ytm-rs#acknowledgements). yt-rs giữ nguyên giấy phép [GPL-3.0](LICENSE).
