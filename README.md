# yt-rs

App xem YouTube cho máy tính, viết bằng Rust. yt-rs là bản fork của [Aeri (ytm-rs)](https://github.com/grapedjuice/ytm-rs), giữ nguyên phần nghe YouTube Music và thêm phần duyệt, xem video.

![Trang xem video](docs/yt-rs/xem.jpg)

## Chức năng

- Tìm kiếm, trang kênh, playlist, kênh đăng ký và video đã xem.
- Xem video tới 1080p, có tua, toàn màn hình và cửa sổ nổi.
- Phụ đề, hiện được hai ngôn ngữ cùng lúc nếu video có sẵn.
- Mô tả có link và mốc thời gian bấm được, video liên quan, bình luận.
- Tự phát video kế tiếp.
- Nghe YouTube Music với các chức năng của Aeri.

![Kết quả tìm kiếm](docs/yt-rs/tim-kiem.jpg)

## Cài trên macOS

Máy cần có Command Line Tools (`xcode-select --install`) và Rust (`brew install rust`).

```sh
git clone https://github.com/phamkhanhminhman97/yt-rs.git
cd yt-rs
cargo build --release --locked
sh macos/bundle.sh target/release/ytm-rs 0.5.0 target/release
ditto target/release/yt-rs.app /Applications/yt-rs.app
```

Build mất khoảng 6 phút trên M1 Pro. App mới được chạy thử trên máy này, chưa thử trên Windows và Linux.

Muốn cập nhật thì chạy `git pull` rồi làm lại ba lệnh cuối.

## Cách dùng

| Việc | Cách làm |
|---|---|
| Tìm video | Gõ vào ô tìm kiếm khi đang ở trang YouTube |
| Mở link | Dán link video, kênh hoặc playlist vào ô tìm kiếm |
| Toàn màn hình | Nhấn F hoặc bấm đúp vào video, Esc để thoát |
| Phụ đề, chất lượng, cửa sổ nổi | Đưa chuột vào video rồi bấm nút tương ứng |
| Xem đề xuất, kênh đăng ký, video đã xem | Bấm **Sign in** ở thanh bên |

## Giới hạn

- Chưa phát được livestream.
- Video được giải mã bằng CPU, 1080p60 dùng gần hết một lõi M1 Pro.
- Các trang cần đăng nhập (đề xuất, kênh đăng ký, video đã xem) chưa được kiểm.
- Đây là app không chính thức. YouTube thay đổi thì app có thể hỏng cho tới khi được sửa.

## Tài liệu và giấy phép

Cấu trúc mã, lệnh kiểm tra và cách kéo bản vá từ Aeri nằm ở [YT-RS.md](YT-RS.md). Dữ liệu app gửi đi đâu được ghi trong [PRIVACY.md](PRIVACY.md) của Aeri.

Giấy phép [GPL-3.0](LICENSE). Phần lớn mã là của [Aeri và những người đóng góp](https://github.com/grapedjuice/ytm-rs), cùng các dự án trong [danh sách ghi công của Aeri](https://github.com/grapedjuice/ytm-rs#acknowledgements).
