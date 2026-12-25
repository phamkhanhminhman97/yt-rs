### The player: the bar along the bottom, now playing and the mini player.

# For screen readers, on the time beside the progress line ("0:36 / 1:27"), which a
# click switches to the time left ("-0:51 / 1:27") and back. { $time } is the time as shown.
player-time-show-left = { $time }. Показать оставшееся время
player-time-show-length = { $time }. Показать длительность трека
# For screen readers, a song marked E: { $title } is its title.
player-song-explicit = { $title }, Ненормативная лексика

# From the interface-wide catalog (#228).
player-full-screen = Полноэкранный режим
player-exit-full-screen = Выйти из полноэкранного режима
player-pip = Картинка в картинке
player-with-shortcut = { $action } ({ $key })
player-fit-video = Вписать в экран
player-fill-video = Заполнить экран
player-comments = Комментарии
# YouTube's graph of the parts of a song people play again, shown over the progress line.
player-most-replayed = Чаще всего переслушивают
# The time tip over the progress line, at that graph's highest part. { $time } is like 0:58.
player-most-replayed-at = Чаще всего переслушивают · { $time }
player-related = Похожие
player-loading-related = Загрузка похожих…
player-no-related = Нет похожих треков для этой песни
player-related-load-failed = Не удалось загрузить похожую музыку
player-nothing-playing = Ничего не играет
player-full-window = Полное окно
player-more = Больше
player-less = Меньше
player-volume-level = Громкость { $percent }%
player-speed-pitch-details = { $name } · { $details }
player-pitch-semitones = { $count ->
    [one] { $pitch } полутон
    [few] { $pitch } полутона
    [many] { $pitch } полутонов
   *[other] { $pitch } полутона
}
player-playing-playlist = Из плейлиста
player-playing-album = Из альбома
player-playing-artist = Со страницы исполнителя
player-playing-podcast = Из подкаста
player-shuffle-on = Включить перемешивание
player-shuffle-off = Выключить перемешивание
player-repeat-off = Выключить повтор
player-repeat-all = Повторять всё
player-repeat-one = Повторять этот трек
player-hide-queue = Скрыть очередь
player-show-queue = Показать очередь
player-play-item = Воспроизвести «{ $title }»
player-pause-item = Поставить «{ $title }» на паузу
player-next-song = Следующий трек
player-previous-song = Предыдущий трек
player-play-next = Играть следующим
player-start-radio = Включить радио
player-go-to-album = К альбому
player-go-to-artist = К исполнителю
player-sleep-timer = Таймер сна
player-sleep-off = Выкл.
player-sleep-minutes = { $minutes } мин
player-sleep-song-end = Конец трека
