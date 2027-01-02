# yt-rs

yt-rs là bản fork của [Aeri (ytm-rs)](https://github.com/grapedjuice/ytm-rs), client YouTube Music viết bằng Rust và egui. Fork thêm phần duyệt và xem video của youtube.com, và bỏ những phần của Aeri không cần cho việc xem và nghe trên một máy (mục 3). Giấy phép là GPL-3.0-only như bản gốc.

`README.md` là của fork, viết ngắn cho người dùng. `CONTRIBUTING.md` và các tài liệu khác là của upstream, giữ nguyên để merge không vướng. Phần kỹ thuật riêng của fork ghi ở file này.

## 1. Hiện trạng, 27/12/2026

| Mục | Giá trị |
|---|---|
| Gốc fork | upstream `main` tại `e906fcf`, bản 0.5.0 |
| Nhánh | `youtube`, commit đầu là nguyên mã Aeri 0.5.0 gộp một lần, các commit sau là phần fork. Lịch sử đầy đủ của Aeri nằm ở repo gốc |
| Remote | `origin` là https://github.com/phamkhanhminhman97/yt-rs (công khai). `upstream` là https://github.com/grapedjuice/ytm-rs.git, URL push đã vô hiệu |
| App | `/Applications/yt-rs.app`, bundle id `io.github.phamkhanhminhman97.yt-rs` |
| Dữ liệu | `~/Library/Application Support/yt-rs` và Keychain service `yt-rs`. Aeri dùng tên `ytm-rs` nên hai app không dùng chung cài đặt hay phiên đăng nhập |
| Tự cập nhật | đã bỏ hẳn khỏi mã. Bản phát hành của Aeri không ghi đè được app này |

## 2. Tính năng thêm

| Chỗ | Có gì |
|---|---|
| Thanh bên | YouTube, Kênh đăng ký, Video đã xem, Xem sau. Bên dưới vạch chia là các mục nhạc của Aeri. App mở ở trang YouTube, đổi được ở Settings › General › Window › Open on. Thu gọn thì còn 84 px, biểu tượng có tên bên dưới như youtube.com, không hiện playlist |
| Trang YouTube | Đã đăng nhập thì hiện đề xuất của tài khoản. Chưa đăng nhập thì hiện bảng video đang thịnh hành |
| Tìm kiếm | Ô tìm kiếm ở các trang YouTube tìm trên YouTube, lọc theo loại, ngày tải lên, thời lượng, lượt xem. Chip Nhạc chuyển cùng từ khoá sang tìm trên YouTube Music |
| Kênh | Banner, ảnh đại diện, nút Đăng ký, các tab Video, Shorts, Trực tiếp, Danh sách phát |
| Playlist | Phát tất cả, Trộn bài |
| Trang xem | Video ngay trong trang, tiêu đề, kênh, lượt thích, chép link, mô tả có link và mốc thời gian bấm được, tab Liên quan và Bình luận |
| Thanh điều khiển video | Xếp như youtube.com, dùng chung cho trang xem và toàn màn hình. Trái là phát, âm lượng (rê chuột thì mở thanh trượt), thời gian. Phải là tự động phát, phụ đề, bánh răng, PiP, chế độ rạp, toàn màn hình. Cửa sổ hẹp thì bỏ bớt nút từ PiP trở đi. Đường tua có khe ở mỗi chương |
| Menu bánh răng | Bản âm thanh (khi video có lồng tiếng), phụ đề kèm ngôn ngữ thứ hai, hẹn giờ ngủ, tốc độ 0,5 tới 2, chất lượng kèm số khung mỗi giây. Mặc định 1080p. Có 1440p và 4K khi máy giải mã được VP9 bằng phần cứng. Lúc đổi chất lượng, bản đang xem chạy tiếp tới khi bản mới có hình |
| Thanh tua | Rê chuột thì hiện ảnh nhỏ của đoạn đó, giờ và tên chương, ở cả trang xem và toàn màn hình |
| Dưới và cạnh video | Nút thích, nút lưu vào Xem sau, tab Chương khi video có chương |
| Phím ở trang xem | J và L tua 10 giây, K dừng hoặc phát, C bật tắt phụ đề, M tắt tiếng, T chế độ rạp, F toàn màn hình. Ở các trang khác L không còn làm gì |
| Tự phát tiếp | Hết video thì phát video YouTube gợi ý |
| Dán link | Dán link video, kênh hoặc playlist vào ô tìm kiếm ở trang YouTube sẽ mở trang tương ứng |
| Thanh phát | Bấm vào tên video đang phát sẽ mở trang xem |
| Livestream | Chưa phát được. Trang xem báo như vậy và có nút mở video bằng trình duyệt |

Cuộn tới cuối danh sách thì trang tải thêm. Shorts bị ẩn khỏi lưới, trừ tab Shorts của kênh và bộ lọc Shorts.

## 3. Phần dùng lại và phần đã bỏ của Aeri

Bỏ ngày 25/12/2026, làm hai đợt. Mã, bản dịch, test và thư viện đi kèm đều đã gỡ. Sáu dòng cuối bảng là đợt hai.

| Đã bỏ | File của upstream |
|---|---|
| Hiện bài đang nghe trên Discord | `src/discord.rs` |
| Last.fm, ListenBrainz | `src/lastfm.rs`, `src/listenbrainz.rs`, `src/scrobble_*.rs` |
| Điều khiển từ xa, Stream Deck | `src/remote.rs` |
| Mở link Spotify, Apple Music, Shazam | `src/elsewhere.rs` |
| Chuyển playlist Spotify, đăng nhập Spotify | `src/transfer/`, `src/ui/transfer.rs` |
| Recap và lịch sử nghe trên máy | `src/history.rs`, `src/recap.rs`, `src/raster.rs`, `src/ui/recap*.rs` |
| Nhận diện bài hát | `src/recognize/`, `src/ui/recognize.rs` |
| Listen together | `src/jam.rs`, `src/ui/jam.rs`, `server/` |
| Sing, tách giọng để hát theo | `src/sing/`, `src/ui/sing.rs` |
| Nguồn nhạc riêng | `src/sources.rs`, `src/dash.rs`, `src/lookups.rs` |
| Chromecast, AirPlay | `src/chromecast.rs`, `src/airplay.rs`, `src/airplay/` |
| Tự cập nhật, ghi chú phát hành | `src/update.rs`, `src/ui/notes.rs` |
| Tải nhạc về máy, giữ playlist trong máy, bìa đọc từ file đã tải | `src/downloads.rs`, `src/downloads/`, `src/mp3.rs`, `src/m4a.rs`, `src/ui/move_downloads.rs`, `src/ui/offline_playlists.rs` |
| Lời bài hát, dịch và phiên âm lời | `src/lyrics.rs`, `src/lyrics_cache.rs`, `src/translate.rs`, `src/turnstile.rs`, `src/ui/karaoke.rs`, `src/ui/lyric_prefs.rs`, `src/ui/lyrics_ask.rs` |
| Equalizer | `src/audio/eq.rs` |
| Tiếng vang | `src/audio/reverb.rs` |
| yt-dlp và Node.js | `src/ytdlp.rs`, `src/node.rs` |
| Luồng dự phòng, chỉ chạy được nhờ yt-dlp | các đoạn trong `src/backend.rs` và `src/hls.rs` |

`src/update.rs` còn lại vài hàm vẫn cần (số bản build, chỗ cài, khởi động lại), nay nằm ở `src/install.rs`. `src/destination.rs` chỉ còn thiết bị âm thanh của máy, lựa chọn Chromecast hay AirPlay đã lưu từ trước được đọc thành thiết bị mặc định.

Những thứ nằm sát phần đã bỏ mà vẫn giữ.

- Tốc độ phát, đổi tông và "nhớ riêng cho bài này" (`src/audio/tempo.rs`, `src/ui/song_sound.rs`). Bài đã nhớ từ trước vẫn giữ tốc độ, phần equalizer và vang của nó bị bỏ qua.
- Bộ giải chữ ký nhúng sẵn (`src/jsc.rs`, QuickJS và `assets/ejs`). Nó chạy trong app, không cần Node.js. Đường phát của tài khoản đã đăng nhập phải có nó.
- Phụ đề của video YouTube.
- Theme cài từ bên ngoài vẫn đọc được. Phần `lyrics` trong theme chỉ còn trường `font` được dùng, các trường khác bị bỏ qua.

Không còn yt-dlp thì video mà client visionOS không trả (thường là video giới hạn tuổi) chỉ còn đường đi qua tài khoản đã đăng nhập. App hỏi web player trước nếu tài khoản có Premium, rồi tới player của TV. Phần `signed_in_order` trong `src/backend.rs` quyết định thứ tự này.

| Số đo | Đầu ngày | Sau đợt một | Sau đợt hai và chuyển sang giải mã phần cứng |
|---|---|---|---|
| File chạy trong app | 42,68 MB | 34,99 MB | 29,71 MB |
| Dòng Rust trong `src` | 172.456 | 130.722 | 104.488 |
| Gói trong `Cargo.lock` | 815 | 778 | 753 |
| RAM ở trang YouTube, cửa sổ 1200x780 | 71 và 75 MB | 78 và 81 MB | 65 và 65 MB |
| RAM lúc xem 1080p60, cửa sổ 1200x780 | 182 và 188 MB | 177 tới 190 MB | 95 tới 101 MB |
| CPU lúc xem 1080p60, cửa sổ 1200x780 | không đo | 80 và 93% một lõi | 32 và 34%, cộng 9% ở tiến trình giải mã |
| Như trên, cửa sổ 1920x1050 | không đo | 95%, 189 MB | 37% cộng 10%, 124 MB |

Hai cột sau đo xen kẽ trên cùng máy, lúc 21:51 tới 21:59 ngày 25/12/2026. RAM là số `footprint` của app. Tiến trình giải mã là `VTDecoderXPCService` của macOS, đo riêng thấy khoảng 51 MB lúc phát 1080p60 và 25 MB lúc phát 720p, chưa cộng vào bảng. RAM giảm chủ yếu nhờ khung hình không còn nằm trong heap của app. Bỏ chức năng làm file nhỏ đi chứ gần như không đổi RAM.

Phần dùng lại.

| Việc | File của upstream |
|---|---|
| Lấy địa chỉ stream qua client visionOS của InnerTube, chuyển sang HLS khi địa chỉ file bị chặn sau 1 MiB | `src/innertube.rs`, `src/hls.rs` |
| Tải theo khối, ưu tiên chỗ đang phát và chỗ vừa tua | `src/stream.rs` |
| Máy âm thanh, hàng đợi, thanh phát, phím media | `src/audio.rs`, `src/ui/playback.rs`, `src/ui/queue.rs`, `src/media.rs` |
| Tải và tách khung H.264, khung hình lấy theo đồng hồ của âm thanh | `src/video.rs`, `video_frame` trong `src/ui/nowplaying.rs`. Phần giải mã đã thay, xem mục 4 |
| Đăng nhập, proxy, kho bí mật | `src/login.rs`, `src/proxy.rs`, `src/vault.rs` |
| Bình luận, menu chuột phải, mini player, cài đặt, giao diện, bản dịch | `src/ui/comments.rs`, `src/ui/widgets.rs`, `src/ui/mini.rs`, `locales/` |

Một video YouTube đi qua app như một bài hát có hình. Trang xem là nơi hình đó luôn hiện, bất kể công tắc Song/Video ở chỗ khác.

## 4. Bản đồ mã của phần fork

File mới.

| File | Chứa gì |
|---|---|
| `src/fork.rs` | Các hằng tách fork khỏi Aeri. Tên thư mục dữ liệu và Keychain, tên cửa sổ, launch agent, chất lượng video mặc định 1080 |
| `src/tube.rs` | Gọi InnerTube của youtube.com bằng client WEB (`search`, `browse`, `next`), đọc video, kênh, playlist, trang xem, phụ đề. Có test đơn vị và một test gọi mạng thật tên `live`, mặc định bỏ qua |
| `src/ui/tube.rs` | Trạng thái các trang YouTube, lưới thẻ, đầu trang kênh và playlist, trang xem, phụ đề, các hàm móc mà mã upstream gọi |
| `src/ui/video_bar.rs` | Thanh điều khiển trên video và menu bánh răng, lúc nào thì hiện, biểu tượng loé khi phát hoặc dừng |
| `assets/icon/icon.svg`, `icon-small.svg` | Icon của app, bản sau dùng cho cỡ 16 và 24 px. Các file `icon.ico`, `icon.png`, `icon-macos.png`, `icon-macos-16.png` đều dựng từ hai file này |
| `locales/en-US/tube.ftl`, `locales/vi-VN/tube.ftl` | Chữ của phần YouTube. Ngôn ngữ khác rơi về tiếng Anh. Mười câu mô tả trong Cài đặt từng nhắc tới lời hay tải nhạc cũng vậy, vì chỉ viết lại cho tiếng Anh và tiếng Việt |
| `src/video/hard.rs` | Giải mã H.264, và VP9 cho mức trên 1080p, bằng VideoToolbox trên macOS. VP9 phải đăng ký với macOS trước (`plays_vp9`). Khung ra là NV12 nằm trong IOSurface, và được xếp lại theo thứ tự hiển thị. Khung chỉ cần giải mã để đi tới chỗ vừa tua thì không xuất ảnh và không chờ nhau |
| `src/video/screen.rs` | Đưa IOSurface vào texture OpenGL và đổi YUV sang RGB bằng shader, không chép khung hình qua RAM của app |
| `src/video/soft.rs` | OpenH264 trên CPU, dùng cho Windows, Linux và để đối chiếu trong test. Đang chạy renderer wgpu thì khung từ VideoToolbox được chép ra thành ảnh thường |
| `src/wait.rs` | Chờ một file tải được và huỷ giữa chừng, tách ra từ `src/ytdlp.rs` |
| `.cargo/config.toml` | Đặt thư mục build ở `~/Library/Caches/yt-rs/target`, ngoài workspace. File này là của riêng máy này vì đường dẫn tính theo vị trí repo, nên nó nằm trong `.git/info/exclude` và không được commit. Clone ở chỗ khác thì Cargo build vào `target/` như upstream |

Chỗ móc vào mã upstream. Danh sách đầy đủ lấy bằng `git diff --stat upstream/main`, trong đó phần lớn dòng bị xoá là của mục 3. Phần lớn chỗ móc có chú thích chứa chữ `yt-rs`.

| File | Thay đổi |
|---|---|
| `src/main.rs` | Khai báo hai module `fork` và `tube`, tên cửa sổ, thư mục dữ liệu |
| `src/vault.rs`, `src/autostart.rs` | Tên Keychain, tên launch agent |
| `src/innertube.rs` | `player_response` nhớ câu trả lời của 8 video gần nhất trong 4 giờ, theo video, visitor ID và đường ra mạng, trong đó tối đa 4 video mới được rê chuột tới. Tiếng, hình và menu bánh răng đọc chung câu trả lời đó. Nhiều nơi hỏi cùng lúc thì chỉ gửi một yêu cầu và cùng nhận kết quả, kể cả khi bị từ chối. Câu trả lời luôn bằng tiếng Anh, tên bản âm thanh và phụ đề được dịch bằng bảng tên ngôn ngữ của app (`translated` trong `src/tube.rs`). `forget` bỏ nó khi địa chỉ bị từ chối. `Storyboard` đọc ảnh nhỏ của thanh tua. `hls_video` chọn được luồng VP9. Chọn được bản âm thanh theo id. Mức chất lượng lấy theo tên YouTube đặt (`named`), nên 1080x1920 là 1080p và 2560x1072 của phim là 1440p |
| `src/backend.rs` | `set_audio_track` nhớ bản âm thanh đã chọn cho video đang xem. Khi đã chọn thì hỏi client visionOS trước và không dùng bản lưu trên đĩa. Tiếng và hình đi bằng HLS từ đầu (Aeri tải thẳng file trước, bị chặn mới chuyển), `files_cut` chỉ còn ghi rằng file bị chặn. Client visionOS đã từ chối video thì không hỏi lại cho đường file (`no_video`). `expect_video` hỏi trước video mà chuột đang dừng trên thẻ 0,4 giây, và nghỉ 5 phút sau khi YouTube đòi xác minh bot. `ask_visionos` thử IPv4 khi bị từ chối qua IPv6 |
| `src/proxy.rs` | Đường ra chỉ dùng IPv4 (`Ways::try_ipv4`). Aeri chỉ có chiều từ IPv4 sang IPv6 |
| `src/stream.rs` | Tiếng qua HLS dài hơn 60 đoạn (khoảng 5 phút) chỉ tải trước 12 đoạn, vì googlevideo trả 401 khi một video bị hỏi quá khoảng 100 yêu cầu trong một giây (`hurried`). Gặp 401 thì nghỉ 1,5 giây rồi hỏi lại. Bài kế được tải trước khi 12 đoạn đó đã đủ (`settled`), và đoạn im lặng ở cuối được dò khi 30 giây cuối đã có trong bộ nhớ (`end_in_memory`) |
| `src/hls.rs` | Đọc `EXT-X-MAP`, phần đầu của luồng VP9 |
| `src/appicon.rs`, `macos/bundle.sh` | Icon mặc định là của yt-rs thay cho con ma của Aeri, file icns có thêm cỡ 512 và 1024 |
| `src/ui/mod.rs` | `Page::Tube`, `App.tube`, `START_PAGES` thêm `youtube` và là mặc định, `go()` mở trang kênh, `refresh`, ô tìm kiếm, gọi `tube::pump` mỗi khung hình, giữ video khi đang ở trang xem, lưu cài đặt phụ đề, dev hook `YTM_PAGE` |
| `src/ui/pages.rs` | Trang xem tự dàn trong cả vùng trang, nhánh `Page::Tube` |
| `src/ui/shell.rs` | Ba mục thanh bên và vạch chia, chữ logo, gợi ý ô tìm kiếm, gửi tìm kiếm và link dán sang phần YouTube, thanh thu gọn có tên trang (`rail_w`, `RAIL_INNER`) |
| `src/ui/titlebar.rs` | Ba nút cửa sổ của macOS dời sang trái 8 điểm để thanh thu gọn hẹp lại |
| `src/ui/playback.rs` | `shown_video` luôn đúng ở trang xem, `top_up` nhường cho `tube::top_up`, `reopen` mở lại luồng đúng chỗ đang xem khi đổi bản âm thanh |
| `src/ui/actions.rs` | Bấm thanh phát mở trang xem, phím F, các phím của trang xem (`tube::keys`), PiP từ trang xem là cửa sổ video, bỏ qua toàn màn hình thật khi chạy thử nền |
| `src/ui/responses.rs` | Đổi chất lượng thì bản mới được giao cho bản đang chạy (`Player::go_on_as`). Bản mới hỏng thì app báo và trả cài đặt về mức đang phát |
| `src/ui/nowplaying.rs` | Toàn màn hình dùng `video_bar`, `seek_line` vẽ khe chương, tên chương và ảnh nhỏ (`seek_preview`), vẽ phụ đề ở toàn màn hình |
| `src/ytm.rs`, `src/ytmapi.rs` | `report_play` hỏi player của youtube.com khi YouTube Music từ chối video, rồi báo lượt xem theo client đó |
| `src/webmusic.rs`, `src/login.rs` | Đăng nhập bằng cookie và cửa sổ đăng nhập Google nhận cả phiên chỉ có `__Secure-3PAPISID`, dùng nó thay `SAPISID` khi ký yêu cầu, như youtube.com và yt-dlp |
| `src/theme.rs`, `src/ui/vector.rs`, `src/ui/widgets.rs` | Biểu tượng của YouTube, Kênh đăng ký và Xem sau, vẽ từ đường nét như `WIFI_OFF` |
| `src/ui/palette.rs` | Biểu tượng cho trang YouTube trong bảng lệnh |
| `src/ui/mod.rs`, `src/ui/shell.rs` (nhịp vẽ) | Đang có video thì cả cửa sổ vẽ theo khung của video, không hẹn thêm 30 khung mỗi giây. Nền trôi vẽ 15 khung mỗi giây (`browse_gap`), và 30 khi người dùng tăng tốc độ hoặc độ sáng nền. Trang chủ nhạc và `home.json` chỉ được hỏi và đọc khi mở tới |
| `src/heatmap.rs` | `read` đọc đồ thị xem lại và số lượt thích ngay từ câu trả lời của trang xem, nên mỗi video bớt một yêu cầu `next`. Số lượt thích đọc được ở cả 23 ngôn ngữ |
| `build.rs`, `src/i18n.rs` | Bản dịch nằm trong file chạy ở dạng nén (2,5 MB còn khoảng 0,5 MB), chỉ giải nén ngôn ngữ đang dùng và tiếng Anh |
| `vendor/epaint/src/text/font_definitions.rs` | Bản release không kèm hai font chữ mặc định của egui (670 KB). Bản debug và test vẫn có |
| `vendor/souvlaki/src/platform/macos/mod.rs` | Bìa gửi cho phím media được giải phóng khi đổi bài. Bản gốc giữ lại mọi bìa |
| `src/video.rs` | Hai kiểu khung (điểm ảnh hoặc IOSurface). Giữ sẵn 4 khung trên macOS và 6 khung ở hệ khác, Aeri giữ 12. Tải trước tối đa 40 giây hoặc 32 MB, ít nhất 2 đoạn (mỗi đoạn khoảng 5 giây), và giữ lại tối đa 8 MB đã xem, ở dạng nén (`Ahead`). Cỡ của đoạn HLS chưa tải được ước lượng từ `BANDWIDTH` trong danh sách. HLS không tải được, không đọc được hoặc không giải mã được thì chuyển sang tải thẳng file ở đúng chỗ đó, và ngược lại. Đang chờ một đoạn mà bạn tua đi chỗ khác thì bỏ chờ trong 50 ms (`unless_moot`). Aeri chỉ tải đoạn kế tiếp khi đã giải mã hết đoạn đang xem, nên hình khựng ở chỗ nối. Hình đứng quá 0,1 giây thì log có dòng `the picture stood still`. Đồng hồ hình được làm mượt và app chỉ vẽ lại khi có khung mới (`Player::now`, `Player::next_due`) |
| `macos/Info.plist`, `macos/InfoPlist.strings`, `macos/bundle.sh` | Biến `MallocLargeCache=0` để macOS không giữ lại khung hình đã giải phóng (chỉ có tác dụng khi mở qua Finder, Dock hay `open`), tên app, bundle id, tên file `yt-rs.app`. File chạy bên trong vẫn tên `ytm-rs` |
| `src/macos.rs`, `vendor/winit/src/platform_impl/macos/event_loop.rs` | Chỉ tác động khi chạy thử nền trên macOS. Cửa sổ trong suốt và bỏ qua chuột, app không lên Dock và không giành bàn phím của app đang dùng |

Các trang YouTube tự gửi yêu cầu trên runtime của backend và nhận câu trả lời ở `tube::pump` mỗi khung hình. Chúng đứng ngoài hai kiểu `Req` và `Resp` của upstream, nên upstream đổi hai kiểu đó thì phần này không vướng.

Trình đọc trong `src/tube.rs` duyệt cả câu trả lời để tìm renderer của video, kênh, playlist (`videoRenderer` và `lockupViewModel`) theo thứ tự xuất hiện. Vị trí của danh sách trong câu trả lời không được dùng tới, vì YouTube đổi bố cục trang thường hơn đổi nội dung từng mục.

## 5. Build, đóng gói, cài

Trước khi build, kiểm hàng đợi đo của đề tài migration theo `AGENTS.md` của workspace.

```sh
cd personal/yt-rs
cargo build --release --locked
sh macos/bundle.sh "$HOME/Library/Caches/yt-rs/target/release/ytm-rs" "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" "$HOME/Library/Caches/yt-rs/target/release"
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

Đổi `src/video` thì chạy thêm `cargo test --locked -- --ignored hard_and_soft_live vp9_live`. Test đầu tải video thật và so từng khung giữa VideoToolbox với OpenH264. Test sau giải mã hai đoạn VP9 1440p. Đổi `src/hls.rs` thì thêm `hls_stream_live`. Khi YouTube từ chối IPv6 của máy thì đặt `YTM_START_IPV4=1` trước các test này, vì chúng gọi thẳng và không tự đổi đường như app. Test `live` nên chạy riêng, chạy chung với các test tải video thì nó từng trượt vì hết giờ chờ mạng.

Kết quả ngày 25/12/2026 trên cây mã cuối. Clippy sạch. 1326 test qua, 21 test bỏ qua theo mặc định (đầu ngày là 2034 và 54, số chênh là test của phần đã bỏ). Tối 26/12/2026, sau phần HLS, tải trước theo dung lượng, ảnh nhỏ và VP9, clippy sạch, 1332 test qua, 22 bỏ qua. Sau khi sửa 16 điểm do hai subagent review tìm ra, clippy sạch, 1342 test qua, 23 bỏ qua, và năm test gọi mạng thật (`live`, `hard_and_soft_live`, `vp9_live`, `hls_stream_live`, `a_long_videos_end_live`) đều qua. Ngày 27/12/2026, sau đợt tối ưu, clippy sạch, 1342 test qua, 23 bỏ qua, năm test gọi mạng thật đều qua, và 95 test của `vendor/epaint` qua.

## 7. Kéo bản vá từ upstream

Từ 25/12/2026 lịch sử của fork tách khỏi Aeri, nên `git merge` không dùng được nữa. Lấy phần khác nhau giữa hai mốc của Aeri rồi áp vào. `e906fcf` là mốc đang dùng.

```sh
git fetch --no-tags upstream
git diff --binary e906fcf upstream/main | git apply --3way --index
```

File không xung đột được sửa và đưa vào index sẵn. File xung đột có dấu `<<<<<<<`, sửa tay rồi `git add`. `README.md` thì giữ bản của fork bằng `git checkout --ours README.md && git add README.md`. Upstream sửa một file đã bỏ ở mục 3 thì `git rm` file đó. Các xung đột khác hay nằm ở những chỗ móc trong bảng mục 4 và những chỗ từng gọi tới phần đã bỏ, nhiều nhất là `src/backend.rs`, `src/audio.rs`, `src/ui/mod.rs`, `src/ui/pages.rs` và `src/ui/shell.rs`. Từ khi bỏ chức năng, xung đột sẽ nhiều hơn trước. Nếu chỉ cần theo kịp YouTube thì lấy riêng các file hay phải sửa.

```sh
git diff --binary e906fcf upstream/main -- src/innertube.rs src/hls.rs src/tv.rs src/webmusic.rs src/jsc.rs src/login.rs src/ytm.rs src/ytmapi.rs | git apply --3way --index
```


Chạy lại ba lệnh ở mục 6, thay `e906fcf` ở mục này và mục 1 bằng mốc mới (`git rev-parse --short upstream/main`), rồi commit.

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
- Tải máy khi phát. Số ở bảng cuối mục 3.

Kiểm lại sau khi bỏ chức năng, cũng ở chế độ nền và không đăng nhập. Trang YouTube, trang xem, toàn màn hình, các tab Cài đặt, menu chọn thiết bị âm thanh, tìm nhạc, Khám phá, phát nhạc kèm lời, hàng đợi, mini player.

Kiểm lại sau khi chuyển sang giải mã phần cứng và bỏ đợt hai, bằng bản release, chế độ nền, không đăng nhập. Trang YouTube, tìm kiếm, trang xem 1080p60 và 25 khung mỗi giây, tua, đổi xuống 720p, toàn màn hình, cửa sổ nổi, tìm và phát nhạc, Now playing, hàng đợi, mini player, thẻ tốc độ, các tab Cài đặt, giao diện tiếng Việt.

Kiểm thanh điều khiển và menu bánh răng tối 25/12/2026, chế độ nền, không đăng nhập. Lúc đó YouTube trả `LOGIN_REQUIRED` ("Sign in to confirm you're not a bot") cho phiên ẩn danh, cả với bản cài trước đó. Phần phát vì vậy được thử bằng một bản build tạm hỏi player ở máy chủ giả trên máy này, với video, tiếng và phụ đề tự tạo. Đã thử đổi bản âm thanh, tốc độ, chất lượng, phụ đề hai ngôn ngữ, chương trên thanh tua, toàn màn hình, chế độ rạp, cửa sổ hẹp, giao diện sáng. Ảnh `docs/yt-rs/xem.jpg` cũng chụp bằng bản tạm đó.

Kiểm phần tải trước và thanh thu gọn ngày 26/12/2026. Bảng dưới đo với máy chủ giả trên máy này, 1080p60 10 Mbps, mỗi đoạn trả lời chậm 150 tới 700 ms. Lúc 18:10 cùng ngày đo lại với YouTube thật qua IPv4 (`aqz-KE-bpKQ`, 40 giây). Bản cũ đứng hình 2 lần (933 và 1150 ms), bản mới 0 lần, tua có hình sau 11 tới 33 ms.

| Số đo | Trước | Sau |
|---|---|---|
| Số lần hình đứng trong 40 giây, qua HLS | 7 | 0 |
| Số lần hình đứng trong 25 giây, tải thẳng tệp | 4 | 0 |
| Từ lúc bấm phím tua tới lúc có hình, tải thẳng tệp | 683 tới 1346 ms | 9 tới 105 ms |
| CPU | 30 và 31% một lõi | 26 và 33% |
| RAM | 92 và 102 MB | 120 và 137 MB |

Kiểm sáu thay đổi tối 26/12/2026 (IPv4 dự phòng, HLS từ đầu, tải trước theo dung lượng, hỏi player một lần, ảnh nhỏ trên thanh tua, VP9), bằng bản release, chế độ nền, không đăng nhập, với YouTube thật. Đã thử tua, đổi chất lượng lúc đang phát và lúc tạm dừng, đổi bản âm thanh của một video lồng tiếng, video có chương, tự phát tiếp, toàn màn hình. HLS bị từ chối giữa chừng thì thử với máy chủ giả, app chuyển sang file ở đúng chỗ và có hình sau 69 ms.

Bảng dưới đo với `aqz-KE-bpKQ`, 60 khung mỗi giây, cửa sổ 1200x780.

| Số đo | Bản trước, 1080p | 1080p | 1440p | 4K |
|---|---|---|---|---|
| Số lần hỏi player cho một video | 5 | 1 | 1 | 1 |
| Từ lúc mở luồng hình tới khung đầu | 47 ms | 182 ms | 152 ms | 324 ms |
| Đứng hình khi xem liền, không tua | 0 | 0 | 0 ở bốn lượt, 1 lần (1850 ms) ở một lượt | 0 |
| Từ lúc tua tới lúc có hình | 27 tới 1702 ms | 18 tới 43 ms | 18 tới 580 ms | 1504 và 3922 ms |
| CPU | 18 tới 21% một lõi | 19 tới 28% | 16 tới 20% | 23% |
| RAM | 108 tới 117 MB | 105 tới 111 MB | 115 tới 137 MB | 171 MB |

CPU và RAM ở 1080p là khoảng của bốn lượt đo xen kẽ, 1440p là năm lượt, 4K là một lượt, mỗi lượt 7 tới 40 giây. Lần khựng ở 1440p xảy ra vài giây sau khi mở video. Đo riêng ngay sau đó thì tốc độ tải từng đoạn dao động từ 10 tới 317 Mb/s, nên nhiều khả năng do mạng, nhưng chưa có bằng chứng trực tiếp. Chưa cộng tiến trình giải mã của macOS. Tua ở 4K chậm vì mỗi đoạn nặng tới 23 MB và phải tải hết mới giải mã được. Dòng `the picture stood still` khoảng 4900 ms trong log ngay sau một lần tua là khoảng cách trên video, không phải thời gian chờ.

Kiểm lần sửa 16 điểm, tối 26/12/2026, với YouTube thật, không đăng nhập. Phim 2.39:1 (`UXqq0ZvbOnk`) phát ở 1440p. Menu bản âm thanh tiếng Việt mở mà không hỏi player thêm. Đổi lên 4K rồi chọn lại 1080p ngay thì hình chạy liền. IPv6 bị đòi xác minh bot thì mỗi họ địa chỉ chỉ bị hỏi một lần. Tua nhiều lần liên tiếp ở 4K vẫn mất 1,6 tới 3,7 giây mới có hình. Thanh thu gọn khi đã đăng nhập được xem bằng một bản tạm ép trạng thái đăng nhập.

Đợt tối ưu chiều 27/12/2026, sau khi ba subagent đọc hết mã. Đo xen kẽ bản cũ và bản mới, bản release, chế độ nền, không đăng nhập, cửa sổ 1200x780 trên màn hình Retina 2x. Số lệnh CPU mỗi giây ổn định giữa các lượt (1080p60 bốn lượt là 507 tới 510 và 361 tới 365), còn phần trăm CPU dao động theo xung nhịp nên không dùng để so.

| Cảnh | Triệu lệnh CPU mỗi giây, trước | Sau | Khung mỗi giây, trước | Sau |
|---|---|---|---|---|
| Xem 1080p60 | 510 | 365 | 57 | 57 |
| Xem 1080p 25 khung | 310 | 225 | 34 | 25 |
| Rời trang xem, tiếng vẫn phát | 164 | 120 | 28 | 15 |
| Phát nhạc ở Trang chủ | 211 | 147 | 28 | 15 |

File chạy trong app 29,87 còn 27,92 MB. RAM gần như không đổi (trang YouTube 112 và 109 MB, xem 1080p60 173 tới 178 và 172 tới 173 MB). Ở Retina 2x, 71 MB trong đó là năm vùng đệm cửa sổ 2400x1560 mà lớp OpenGL của macOS giữ, nên RAM tăng theo cỡ cửa sổ và cao hơn các bảng trên, vốn đo ở màn hình 1x. Bảy tám bài nhạc liên tiếp thì bản cũ giữ 12 bìa cho phím media, bản mới giữ 1.

Độ trôi của nền giữa hai khung cách nhau 66 ms là 0,5 tới 1 trên 255 mức màu ở tốc độ mặc định (đo theo ô 16x16), nên vẽ 15 khung mỗi giây khó nhận ra bằng mắt.

Chưa kiểm.

- Liked Music vẫn tải hết khi mở app và khi quay lại cửa sổ sau 10 phút lúc đã đăng nhập. Chưa sửa vì trái tim trên thẻ video đọc từ danh sách này và cần tài khoản thật để thử.
- Luồng chất lượng mới bị hỏng giữa chừng trên YouTube thật. Mới có test đơn vị.
- Chuyển bài có crossfade sau một video dài, nghe bằng tai.
- Phát 1440p và 4K trên máy Mac khác M1 Pro, hoặc trên màn hình 4K thật.
- Tải trước khi rê chuột tiết kiệm được bao lâu. Mới thấy trong log là câu trả lời có trước cú bấm.
- Hẹn giờ ngủ chạy tới lúc dừng, và video dọc.
- Phát video bằng đường của tài khoản đã đăng nhập (video giới hạn tuổi, chất lượng Premium) sau khi bỏ yt-dlp.
- Renderer Metal (wgpu) với giải mã phần cứng.
- Mã riêng của Windows và Linux sau khi bỏ chức năng. Máy này không biên dịch được hai hệ đó. Các script đóng gói trong `linux/`, `installer/` và `.github/` vẫn là của Aeri, có chỗ còn nhắc tới phần đã bỏ.
- Các thao tác ghi khi đã đăng nhập. Gồm bấm Đăng ký, thích, lưu vào Xem sau, gửi bình luận, và lịch sử xem sau bản sửa ngày 25/12. Phần xem (đề xuất, Kênh đăng ký, Video đã xem, trạng thái đã đăng ký, đọc bình luận) đã chạy với tài khoản thật.
- Toàn màn hình thật của macOS.

Giới hạn đã biết.

- Tới 1080p là H.264, trên macOS dùng phần cứng, hệ khác dùng CPU. Trên 1080p là VP9, chỉ có khi macOS báo máy giải mã được VP9 bằng phần cứng, nên Windows và Linux dừng ở 1080p. HDR và AV1 không phát, video HDR phát bản SDR. Video không có bản H.264 sẽ không có hình.
- Tiếng đi bằng HLS là AAC khoảng 128 kbps (itag 234), thay cho Opus khoảng 126 kbps mà bản tải thẳng file ưu tiên. Vì vậy mục Settings › Storage › giữ bài đã nghe trên đĩa không lưu được gì từ luồng này. Nó chỉ còn lưu khi app tải thẳng file hoặc phát qua tài khoản Premium.
- Livestream chưa phát được. Với video đang phát trực tiếp, client visionOS không trả file âm thanh hay H.264 nào dùng được, và phần HLS của upstream chỉ đọc danh sách đoạn cố định của video đã xong. Muốn có thì phải làm thêm phần đọc danh sách HLS tự dài ra cho cả tiếng và hình.
- YouTube xét bot theo địa chỉ. Ngày 26/12/2026 có lúc nó từ chối IPv6 của máy này mà vẫn nhận IPv4, có lúc nhận cả hai. App tự thử họ địa chỉ còn lại và giữ đường đó cho tới khi nó cũng bị từ chối. Cả hai cùng bị từ chối thì phải đăng nhập.
- Khi YouTube đòi đăng nhập với client visionOS thì menu bánh răng không đọc được phụ đề, bản âm thanh và số khung mỗi giây, kể cả khi đã đăng nhập, vì phần này chỉ hỏi client đó. Mở lại bánh răng thì app hỏi lại.
- Ngôn ngữ thứ hai của phụ đề chỉ chọn được trong các phụ đề video có sẵn. Bản dịch tự động của YouTube bị từ chối với mã 429 nên không dùng.
- Phiên đăng nhập của Aeri không chuyển sang. Phải đăng nhập lại trong yt-rs.

## 10. Giấy phép

Mã của Aeri và phần thêm của fork đều theo GPL-3.0-only. Đưa file chạy cho người khác thì phải kèm mã nguồn theo cùng giấy phép.
