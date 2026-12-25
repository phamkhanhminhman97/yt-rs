# yt-rs

yt-rs là bản fork của [Aeri (ytm-rs)](https://github.com/grapedjuice/ytm-rs), client YouTube Music viết bằng Rust và egui. Fork thêm phần duyệt và xem video của youtube.com. Phần nghe nhạc của Aeri còn nguyên. Giấy phép là GPL-3.0-only như bản gốc.

`README.md` là của fork, viết ngắn cho người dùng. `CONTRIBUTING.md` và các tài liệu khác là của upstream, giữ nguyên để merge không vướng. Phần kỹ thuật riêng của fork ghi ở file này.

## 1. Hiện trạng, 25/12/2026

| Mục | Giá trị |
|---|---|
| Gốc fork | upstream `main` tại `e906fcf`, bản 0.5.0 |
| Nhánh | `youtube`, commit đầu là nguyên mã Aeri 0.5.0 gộp một lần, các commit sau là phần fork. Lịch sử đầy đủ của Aeri nằm ở repo gốc |
| Remote | `origin` là https://github.com/phamkhanhminhman97/yt-rs (công khai). `upstream` là https://github.com/grapedjuice/ytm-rs.git, URL push đã vô hiệu |
| App | `/Applications/yt-rs.app`, bundle id `io.github.phamkhanhminhman97.yt-rs` |
| Dữ liệu | `~/Library/Application Support/yt-rs` và Keychain service `yt-rs`. Aeri dùng tên `ytm-rs` nên hai app không dùng chung cài đặt hay phiên đăng nhập |
| Tự cập nhật | tắt. Bản phát hành của Aeri sẽ không ghi đè app này |

## 2. Tính năng thêm

| Chỗ | Có gì |
|---|---|
| Thanh bên | YouTube, Kênh đăng ký, Video đã xem, Xem sau. Bên dưới vạch chia là các mục nhạc của Aeri. App mở ở trang YouTube, đổi được ở Settings › General › Window › Open on |
| Trang YouTube | Đã đăng nhập thì hiện đề xuất của tài khoản. Chưa đăng nhập thì hiện bảng video đang thịnh hành |
| Tìm kiếm | Ô tìm kiếm ở các trang YouTube tìm trên YouTube, lọc theo loại, ngày tải lên, thời lượng, lượt xem. Chip Nhạc chuyển cùng từ khoá sang tìm trên YouTube Music |
| Kênh | Banner, ảnh đại diện, nút Đăng ký, các tab Video, Shorts, Trực tiếp, Danh sách phát |
| Playlist | Phát tất cả, Trộn bài |
| Trang xem | Video ngay trong trang, tiêu đề, kênh, lượt thích, chép link, mô tả có link và mốc thời gian bấm được, tab Liên quan và Bình luận |
| Điều khiển video | Chất lượng tới 1080p, phụ đề (nút CC) kèm ngôn ngữ thứ hai, toàn màn hình bằng nút, bấm đúp hoặc phím F, Esc để quay lại, nút PiP đưa video ra cửa sổ nổi |
| Dưới và cạnh video | Nút thích, nút lưu vào Xem sau, tab Chương khi video có chương |
| Phím ở trang xem | J và L tua 10 giây, K dừng hoặc phát, C bật tắt phụ đề, F toàn màn hình. Ở các trang khác L vẫn mở lời bài hát như Aeri |
| Tự phát tiếp | Hết video thì phát video YouTube gợi ý |
| Dán link | Dán link video, kênh hoặc playlist vào ô tìm kiếm ở trang YouTube sẽ mở trang tương ứng |
| Thanh phát | Bấm vào tên video đang phát sẽ mở trang xem |
| Livestream | Chưa phát được. Trang xem báo như vậy và có nút mở video bằng trình duyệt |

Cuộn tới cuối danh sách thì trang tải thêm. Shorts bị ẩn khỏi lưới, trừ tab Shorts của kênh và bộ lọc Shorts.

## 3. Phần dùng lại của Aeri

| Việc | File của upstream |
|---|---|
| Lấy địa chỉ stream qua client visionOS của InnerTube, chuyển sang HLS khi địa chỉ file bị chặn sau 1 MiB | `src/innertube.rs`, `src/hls.rs` |
| Tải theo khối, ưu tiên chỗ đang phát và chỗ vừa tua | `src/stream.rs` |
| Máy âm thanh, hàng đợi, thanh phát, phím media | `src/audio.rs`, `src/ui/playback.rs`, `src/ui/queue.rs`, `src/media.rs` |
| Giải mã H.264 bằng OpenH264 trên CPU, khung hình lấy theo đồng hồ của âm thanh | `src/video.rs`, `video_frame` trong `src/ui/nowplaying.rs` |
| Đăng nhập, proxy, kho bí mật | `src/login.rs`, `src/proxy.rs`, `src/vault.rs` |
| Bình luận, menu chuột phải, mini player, cài đặt, giao diện, bản dịch | `src/ui/comments.rs`, `src/ui/widgets.rs`, `src/ui/mini.rs`, `locales/` |

Một video YouTube đi qua app như một bài hát có hình. Trang xem là nơi hình đó luôn hiện, bất kể công tắc Song/Video ở chỗ khác.

## 4. Bản đồ mã của phần fork

File mới.

| File | Chứa gì |
|---|---|
| `src/fork.rs` | Các hằng tách fork khỏi Aeri. Tên thư mục dữ liệu và Keychain, tên cửa sổ, launch agent, tắt tự cập nhật, chất lượng video mặc định 1080 |
| `src/tube.rs` | Gọi InnerTube của youtube.com bằng client WEB (`search`, `browse`, `next`), đọc video, kênh, playlist, trang xem, phụ đề. Có test đơn vị và một test gọi mạng thật tên `live`, mặc định bỏ qua |
| `src/ui/tube.rs` | Trạng thái các trang YouTube, lưới thẻ, đầu trang kênh và playlist, trang xem, phụ đề, các hàm móc mà mã upstream gọi |
| `locales/en-US/tube.ftl`, `locales/vi-VN/tube.ftl` | Chữ của phần YouTube. Ngôn ngữ khác rơi về tiếng Anh |
| `.cargo/config.toml` | Đặt thư mục build ở `~/Library/Caches/yt-rs/target`, ngoài workspace. File này là của riêng máy này vì đường dẫn tính theo vị trí repo, nên nó nằm trong `.git/info/exclude` và không được commit. Clone ở chỗ khác thì Cargo build vào `target/` như upstream |

Chỗ móc vào mã upstream. Tính cả `AGENTS.md` là 18 file, 156 dòng thêm và 30 dòng bỏ (25/12/2026). Danh sách đầy đủ lấy bằng `git diff --stat upstream/main`. Phần lớn chỗ móc có chú thích chứa chữ `yt-rs`.

| File | Thay đổi |
|---|---|
| `src/main.rs` | Khai báo hai module `fork` và `tube`, tên cửa sổ, thư mục dữ liệu |
| `src/vault.rs`, `src/autostart.rs`, `src/update.rs` | Tên Keychain, tên launch agent, `installed()` luôn trả `false` |
| `src/innertube.rs` | Thêm `player_response` để đọc danh sách phụ đề |
| `src/ui/mod.rs` | `Page::Tube`, `App.tube`, `START_PAGES` thêm `youtube` và là mặc định, `go()` mở trang kênh, `refresh`, ô tìm kiếm, gọi `tube::pump` mỗi khung hình, giữ video khi đang ở trang xem, lưu cài đặt phụ đề, dev hook `YTM_PAGE` |
| `src/ui/pages.rs` | Trang xem tự dàn trong cả vùng trang, nhánh `Page::Tube` |
| `src/ui/shell.rs` | Ba mục thanh bên và vạch chia, chữ logo, gợi ý ô tìm kiếm, gửi tìm kiếm và link dán sang phần YouTube |
| `src/ui/playback.rs` | `shown_video` luôn đúng ở trang xem, `top_up` nhường cho `tube::top_up` |
| `src/ui/actions.rs` | Bấm thanh phát mở trang xem, phím F, các phím của trang xem (`tube::keys`), PiP từ trang xem là cửa sổ video, bỏ qua toàn màn hình thật khi chạy thử nền |
| `src/ui/nowplaying.rs` | `corner_button` và `quality_button` thành `pub(super)`, vẽ phụ đề ở toàn màn hình |
| `src/ytm.rs`, `src/ytmapi.rs` | `report_play` hỏi player của youtube.com khi YouTube Music từ chối video, rồi báo lượt xem theo client đó |
| `src/theme.rs`, `src/ui/vector.rs`, `src/ui/widgets.rs` | Biểu tượng đồng hồ cho Xem sau, vẽ như biểu tượng Recap |
| `src/ui/palette.rs` | Biểu tượng cho trang YouTube trong bảng lệnh |
| `src/video.rs` | Giữ sẵn 6 khung hình, Aeri giữ 12 |
| `macos/Info.plist`, `macos/InfoPlist.strings`, `macos/bundle.sh` | Biến `MallocLargeCache=0` để macOS không giữ lại khung hình đã giải phóng (chỉ có tác dụng khi mở qua Finder, Dock hay `open`), tên app, bundle id, tên file `yt-rs.app`. File chạy bên trong vẫn tên `ytm-rs` |
| `src/macos.rs`, `vendor/winit/src/platform_impl/macos/event_loop.rs` | Chỉ tác động khi chạy thử nền trên macOS. Cửa sổ trong suốt và bỏ qua chuột, app không lên Dock và không giành bàn phím của app đang dùng |

Các trang YouTube tự gửi yêu cầu trên runtime của backend và nhận câu trả lời ở `tube::pump` mỗi khung hình. Chúng đứng ngoài hai kiểu `Req` và `Resp` của upstream, nên upstream đổi hai kiểu đó thì phần này không vướng.

Trình đọc trong `src/tube.rs` duyệt cả câu trả lời để tìm renderer của video, kênh, playlist (`videoRenderer` và `lockupViewModel`) theo thứ tự xuất hiện. Vị trí của danh sách trong câu trả lời không được dùng tới, vì YouTube đổi bố cục trang thường hơn đổi nội dung từng mục.

## 5. Build, đóng gói, cài

Trước khi build, kiểm hàng đợi đo của đề tài migration theo `AGENTS.md` của workspace.

```sh
cd personal/yt-rs
cargo build --release --locked
sh macos/bundle.sh "$HOME/Library/Caches/yt-rs/target/release/ytm-rs" 0.5.0 "$HOME/Library/Caches/yt-rs/target/release"
ditto "$HOME/Library/Caches/yt-rs/target/release/yt-rs.app" /Applications/yt-rs.app
```

Bản release dùng LTO toàn phần và một codegen unit, riêng bước biên dịch crate chính mất nhiều phút trên M1 Pro. Lúc phát triển dùng `cargo build --locked`, file chạy nằm ở `~/Library/Caches/yt-rs/target/debug/ytm-rs`.

App ký ad hoc. Bản build tại máy không mang cờ quarantine nên mở được ngay. Chép sang máy khác thì macOS hỏi ở lần mở đầu.

## 6. Lệnh kiểm tra trước khi báo xong

```sh
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -- --ignored tube::tests::live --nocapture
```

Lệnh thứ ba gọi youtube.com thật, không đăng nhập. Chạy nó sau khi sửa `src/tube.rs` và khi nghi YouTube đổi câu trả lời. Sau đó chạy app thật và nói rõ đã thử gì.

Kết quả ngày 25/12/2026 trên cây mã cuối. Clippy sạch. 2031 test qua, 54 test bỏ qua theo mặc định. Test `live` qua.

## 7. Kéo bản vá từ upstream

Từ 25/12/2026 lịch sử của fork tách khỏi Aeri, nên `git merge` không dùng được nữa. Lấy phần khác nhau giữa hai mốc của Aeri rồi áp vào. `e906fcf` là mốc đang dùng.

```sh
git fetch --no-tags upstream
git diff --binary e906fcf upstream/main | git apply --3way --index
```

File không xung đột được sửa và đưa vào index sẵn. File xung đột có dấu `<<<<<<<`, sửa tay rồi `git add`. `README.md` thì giữ bản của fork bằng `git checkout --ours README.md && git add README.md`. Các xung đột khác hay nằm ở những chỗ móc trong bảng mục 4, nhiều nhất là `src/ui/mod.rs` và `src/ui/shell.rs`.

Chạy lại ba lệnh ở mục 6, commit, rồi thay `e906fcf` ở mục này và mục 1 bằng mốc mới (`git rev-parse --short upstream/main`).

Nhánh `main` và các tag trên máy này vẫn là lịch sử của Aeri. Đừng push chúng lên `origin`.

Khi YouTube đổi phía youtube.com thì xem hai chỗ trong `src/tube.rs`. Hằng `VERSION` là phiên bản client WEB, đang cố định ở `2.20251120.01.00`. Hàm `walk` là nơi liệt kê các renderer được đọc.

## 8. Dev hook

Hook của upstream dùng được nguyên. `YTM_DATA_DIR` đặt thư mục dữ liệu tạm, `YTM_BACKGROUND=1` mở cửa sổ ngoài màn hình, `YTM_MUTE=1` tắt tiếng, `YTM_SIZE=WxH` đặt cỡ cửa sổ, `YTM_SCRIPT` chạy kịch bản bấm và chụp ảnh, `YTM_SCRIPT_DIR` là nơi lưu ảnh, `YTM_LOG` là file log.

Fork thêm các giá trị sau cho `YTM_PAGE`.

| Giá trị | Mở gì |
|---|---|
| `youtube` | Trang YouTube |
| `tube-subs`, `tube-history` | Kênh đăng ký, Video đã xem |
| `tube-search:<từ khoá>` | Kết quả tìm kiếm |
| `tube-channel:<id kênh>` | Trang kênh |
| `tube-playlist:<id playlist>` | Trang playlist |
| `watch:<id video>` | Phát video ở trang xem |

Ví dụ chạy thử không hiện cửa sổ và không ra tiếng.

```sh
YTM_DATA_DIR=/tmp/ytrs-data YTM_BACKGROUND=1 YTM_MUTE=1 YTM_PAGE=watch:aqz-KE-bpKQ \
  YTM_SCRIPT_DIR=/tmp/ytrs-shots YTM_SCRIPT="12:s:watch;13:q" \
  ~/Library/Caches/yt-rs/target/debug/ytm-rs
```

Trên macOS, bản chạy nền không làm phiền người đang dùng máy. Cửa sổ trong suốt và bỏ qua chuột, app không lên Dock và không giành vị trí của app đang đứng trước. Điều này đúng cho cả file chạy trần lẫn file chạy nằm trong `yt-rs.app`. Phần này do fork thêm ngày 25/12/2026, sau khi đo thấy bản của upstream giành bàn phím khoảng 2 giây mỗi lần mở và để lộ một dải 60 pt của cửa sổ ở mép màn hình ngoài. macOS vẫn kéo cửa sổ từ x = -4000 về sát mép một màn hình (đo được x = -3780 khi có màn hình ngoài bên trái, x = -1880 khi chỉ có màn hình của máy), nhưng cửa sổ không còn hiện hình.

Xem cửa sổ đang ở đâu bằng `CGWindowListCopyWindowInfo` (một file Swift ngắn là đủ), xem app nào đang đứng trước bằng `lsappinfo front`.

## 9. Đã kiểm và chưa kiểm

Đã kiểm ngày 25/12/2026 bằng chạy thật ở chế độ nền, không đăng nhập, trên MacBook Pro M1 Pro.

- Thanh bên, trang YouTube với bảng thịnh hành, tìm kiếm và cuộn tải thêm, trang kênh, trang playlist.
- Trang xem với video chạy trong trang, mô tả có link, tab Liên quan và Bình luận, nút chất lượng, bố cục cửa sổ hẹp, tua bằng thanh tiến trình.
- Phụ đề một và hai ngôn ngữ.
- Toàn màn hình ở chế độ nền, tức là mới kiểm bố cục và đường vào ra.
- PiP từ trang xem. Cửa sổ nổi 480x270 có hình chạy, bấm đúp thì về lại cửa sổ đầy đủ và video chạy tiếp.
- Thông báo ở video đang phát trực tiếp.
- Tự phát tiếp, thử với một video 19 giây.
- App đã cài ở `/Applications`, mở theo cách thường bằng `open`. Cửa sổ 1200x780 hiện trang YouTube với bảng thịnh hành.
- Tải máy khi phát. Bản release phát 1080p60 dùng khoảng 75 tới 100% một lõi (14 mẫu cách nhau một giây). Bản tối ưu chưa bật LTO phát 1080p30 dùng khoảng 45 tới 50% một lõi.

Chưa kiểm.

- Các thao tác ghi khi đã đăng nhập. Gồm bấm Đăng ký, thích, lưu vào Xem sau, gửi bình luận, và lịch sử xem sau bản sửa ngày 25/12. Phần xem (đề xuất, Kênh đăng ký, Video đã xem, trạng thái đã đăng ký, đọc bình luận) đã chạy với tài khoản thật.
- Toàn màn hình thật của macOS.

Giới hạn đã biết.

- Chỉ giải mã H.264, cao nhất 1080p, trên CPU. Video không có bản H.264 sẽ không có hình.
- Livestream chưa phát được. Với video đang phát trực tiếp, client visionOS không trả file âm thanh hay H.264 nào dùng được, và phần HLS của upstream chỉ đọc danh sách đoạn cố định của video đã xong. Muốn có thì phải làm thêm phần đọc danh sách HLS tự dài ra cho cả tiếng và hình.
- Ngôn ngữ thứ hai của phụ đề chỉ chọn được trong các phụ đề video có sẵn. Bản dịch tự động của YouTube bị từ chối với mã 429 nên không dùng.
- Phiên đăng nhập của Aeri không chuyển sang. Phải đăng nhập lại trong yt-rs.

## 10. Giấy phép

Mã của Aeri và phần thêm của fork đều theo GPL-3.0-only. Đưa file chạy cho người khác thì phải kèm mã nguồn theo cùng giấy phép.
