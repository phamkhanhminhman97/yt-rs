<!-- workspace:start -->
> Repo này nằm trong `minhman-workspace`. Trước khi làm việc, đọc [`../../AGENTS.md`](../../AGENTS.md):
> quy tắc chung cho Claude Code, Codex, Antigravity và bộ nhớ chung ở `../../ai/`.
> Về git, an toàn và công cụ, file đó thắng nếu file này nói khác.
<!-- workspace:end -->

# yt-rs, chỉ dẫn cho agent

Đây là bản fork của Aeri (ytm-rs), app nghe YouTube Music viết bằng Rust, có thêm phần xem YouTube và bỏ bớt nhiều chức năng. Repo **công khai**, làm việc trên nhánh `youtube`. App cài ở `/Applications/yt-rs.app`.

Phần kỹ thuật nằm ở [`YT-RS.md`](YT-RS.md), dài 37 KB. Đọc mục 1 trước, rồi mục hợp với việc.

| Việc | Mục của `YT-RS.md` |
|---|---|
| Thêm hay sửa chức năng | 2 (đang có gì), 3 (đã bỏ gì, đừng thêm lại), 4 (bản đồ mã và chỗ móc vào mã upstream) |
| Build, đóng gói, cài | 5 |
| Kiểm trước khi báo xong | 6, thêm test gọi mạng khi sửa `src/tube.rs`, `src/video` hay `src/hls.rs` |
| Lấy bản vá của Aeri, hoặc YouTube đổi phía họ | 7 |
| Chạy thử không làm phiền máy | 8 |
| Việc còn mở | 9, phần "Chưa kiểm" và "Giới hạn đã biết" |

**Push lên `youtube` có hệ quả công khai.** `.github/workflows/release.yml` của Aeri vẫn chạy theo lịch mỗi ngày trên nhánh này. Khi mã app đổi so với tag gần nhất, nó tự build và đăng một bản nightly lên trang Releases (bản đầu là `v0.5.0-nightly.20261231`). Workflow `advisories.yml` đã tắt ngày 30/12/2026. Nhánh `main` và các tag trên máy là lịch sử của Aeri, không push.

Phần dưới là chỉ dẫn của upstream, giữ nguyên để merge không vướng. Quy định về pull request ở đó chỉ áp dụng khi gửi thay đổi ngược về upstream. Trong fork vẫn theo hai điều của upstream. Chữ hiện cho người dùng đi qua `tr!` và `locales/`. Trước khi báo xong phải chạy `cargo clippy --locked --all-targets -- -D warnings` và `cargo test --locked`, rồi chạy app thật.

---

# Notes for coding agents

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you change anything or open a pull request. In short:

- At most two open pull requests per person at a time. Wait until one is merged or closed before you open another.
- Text people see is American English ("color", "center"), through `tr!` and `locales/en-US/`.
- One pull request, one change. Fill in the [pull request template](.github/pull_request_template.md).
- Before you open it, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` must pass. Then run the app and say what you tried. A build alone is not a check.
