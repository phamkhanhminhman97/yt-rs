### App interface.

status-upload-complete = Unggahan selesai ({ $count }). YouTube Music mungkin memerlukan waktu sekitar satu menit untuk memproses lagu.
status-upload-failed = Gagal mengunggah: { $details }
status-upload-partial = Berhasil diunggah: { $count }. Gagal: { $details }
status-upload-duplicate = { $name } (sudah ada di unggahan Anda)
status-waiting-transfer = Menunggu transfer selesai menambahkan ke Musik yang Disukai…
status-liking-progress = Menambahkan suka: { $done } dari { $total }…
status-unliking-progress = Menghapus suka: { $done } dari { $total }…
status-playlist-created = Playlist dibuat
status-new-playlist-tracks = Lagu ditambahkan ke playlist baru: { $count }
status-playlist-added = Ditambahkan ke playlist
status-added-playlists =
    { $count ->
       *[other] Ditambahkan ke { $count } playlist
    }
status-removed-playlists =
    { $count ->
       *[other] Dihapus dari { $count } playlist
    }
status-playlist-updated = Playlist diperbarui
status-playlists-updated = Playlist diperbarui
status-picture-unreadable = Tidak dapat membaca gambar tersebut. Coba format JPEG, PNG, atau WebP.
status-playlist-sorted = Playlist diurutkan
status-playlist-sort-failed = Gagal mengurutkan playlist
status-playlist-move-failed = YouTube Music tidak menerima pemindahan tersebut
status-library-saved = Disimpan ke koleksi
status-library-removed = Dihapus dari koleksi
status-speed-dial-pinned = Disematkan ke Dengarkan lagi
status-speed-dial-unpinned = Sematan dilepas dari Dengarkan lagi
status-hidden-from-sidebar = Disembunyikan dari bilah samping. Tampilkan lagi dari menunya di Koleksi › Playlist.
status-unsubscribed = Unsubscribe
status-subscribe-failed = Gagal subscribe
status-unsubscribe-failed = Gagal unsubscribe
status-like-success = Suka ditambahkan: { $count }
status-like-refused = YouTube Music tidak menerima perubahan tersebut. Coba lagi nanti.
status-refused-count = Ditolak YouTube Music: { $count }
status-removed-liked = Dihapus dari lagu yang disukai
status-play-premium = “{ $title }” memerlukan YouTube Music Premium
status-play-sign-in = Masuk untuk memutar “{ $title }”
status-age-restricted = dibatasi usia
status-upload-premium = lagu yang diunggah memerlukan YouTube Music Premium di aplikasi ini untuk saat ini
status-songs = { $count ->
   *[other] { $count } lagu
}
status-episodes = { $count ->
   *[other] { $count } episode
}
# { $shown } is { $count } written short: "1.2M".
status-plays = { $shown } pemutaran
status-subscribers = { $shown } subscriber
status-monthly-audience = { $count ->
   *[other] { $shown } pendengar bulanan
    }
status-resumed-at = Melanjutkan dari sebelumnya, pada { $time }
status-settings-exported = Pengaturan diekspor
status-settings-export-failed = Tidak dapat mengekspor pengaturan: { $error }
status-settings-imported = Pengaturan diimpor. Memulai ulang…
status-settings-not-a-settings-file = Itu bukan file pengaturan dari aplikasi ini, atau rusak. Tidak ada yang diubah.
status-settings-from-newer-app = Pengaturan itu berasal dari versi aplikasi yang lebih baru. Perbarui dulu. Tidak ada yang diubah.
status-settings-file-empty = File pengaturan itu tidak berisi pengaturan. Tidak ada yang diubah.
status-settings-file-unreadable = Tidak dapat membaca file itu. Tidak ada yang diubah.
status-settings-bad-value = File pengaturan itu memiliki nilai yang tidak dapat digunakan aplikasi untuk “{ $setting }”. Tidak ada yang diubah.
