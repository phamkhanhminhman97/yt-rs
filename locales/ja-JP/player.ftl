### The player: the bar along the bottom, now playing and the mini player.

# For screen readers, on the time beside the progress line ("0:36 / 1:27"), which a
# click switches to the time left ("-0:51 / 1:27") and back. { $time } is the time as shown.
player-time-show-left = { $time }。残り時間を表示
player-time-show-length = { $time }。曲の長さを表示
# For screen readers, a song marked E: { $title } is its title.
player-song-explicit = { $title }、露骨な表現を含む曲

# From the interface-wide catalog (#228).
player-full-screen = 全画面表示
player-exit-full-screen = 全画面表示を終了
player-pip = ピクチャーインピクチャー
player-with-shortcut = { $action }（{ $key }）
player-fit-video = 画面内に収める
player-fill-video = 画面いっぱいに表示
player-comments = コメント
# The player bar heart's tooltip: how many people like the song on YouTube, "Likes · 69.7K". { $shown } is the count written short.
player-likes = 高評価 · { $shown }
# YouTube's graph of the parts of a song people play again, shown over the progress line.
player-most-replayed = 最も繰り返し再生された部分
# The time tip over the progress line, at that graph's highest part. { $time } is like 0:58.
player-most-replayed-at = 最も繰り返し再生された部分 · { $time }
player-related = 関連コンテンツ
player-loading-related = 関連コンテンツを読み込み中…
player-no-related = この曲に関連するコンテンツはありません
player-related-load-failed = 関連コンテンツを読み込めませんでした
player-nothing-playing = 再生中の曲はありません
player-full-window = 通常ウィンドウ
player-more = もっと見る
player-less = 折りたたむ
player-volume-level = 音量 { $percent }%
player-speed-pitch-details = { $name } · { $details }
player-pitch-semitones =
    { $count ->
       *[other] { $pitch } 半音
    }
player-playing-playlist = プレイリストから再生中
player-playing-album = アルバムから再生中
player-playing-artist = アーティストから再生中
player-playing-podcast = ポッドキャストから再生中
player-shuffle-on = シャッフルをオン
player-shuffle-off = シャッフルをオフ
player-repeat-off = リピートをオフ
player-repeat-all = すべてリピート
player-repeat-one = この曲をリピート
player-hide-queue = 再生キューを非表示
player-show-queue = 再生キューを表示
player-play-item = { $title } を再生
player-pause-item = { $title } を一時停止
player-next-song = 次の曲
player-previous-song = 前の曲
player-play-next = 次に再生
player-start-radio = ラジオを開始
player-go-to-album = アルバムへ移動
player-go-to-artist = アーティストへ移動
player-sleep-timer = スリープタイマー
player-sleep-off = オフ
player-sleep-minutes = { $minutes } 分
player-sleep-song-end = 曲の終了時
