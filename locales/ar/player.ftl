### The player: the bar along the bottom, now playing and the mini player.

# For screen readers, on the time beside the progress line ("0:36 / 1:27"), which a
# click switches to the time left ("-0:51 / 1:27") and back. { $time } is the time as shown.
player-time-show-left = { $time }. عرض الوقت المتبقي
player-time-show-length = { $time }. عرض مدة الأغنية
# For screen readers, a song marked E: { $title } is its title.
player-song-explicit = { $title }، محتوى صريح

# From the interface-wide catalog (#228).
player-full-screen = ملء الشاشة
player-exit-full-screen = الخروج من وضع ملء الشاشة
player-pip = صورة داخل صورة
player-with-shortcut = { $action } ({ $key })
player-fit-video = ملاءمة الشاشة
player-fill-video = ملء مساحة الشاشة
player-comments = التعليقات
# YouTube's graph of the parts of a song people play again, shown over the progress line.
player-most-replayed = الأكثر إعادة
# The time tip over the progress line, at that graph's highest part. { $time } is like 0:58.
player-most-replayed-at = الأكثر إعادة · { $time }
player-related = ذات صلة
player-loading-related = جارٍ تحميل المحتوى ذي الصلة…
player-no-related = لا يوجد محتوى ذو صلة لهذه الأغنية
player-related-load-failed = تعذّر تحميل الموسيقى ذات الصلة
player-nothing-playing = لا يوجد شيء قيد التشغيل
player-full-window = ملء النافذة
player-more = المزيد
player-less = أقل
player-volume-level = مستوى الصوت { $percent }%
player-speed-pitch-details = { $name } · { $details }
player-pitch-semitones = { $count ->
    [zero] { $pitch } نصف درجة
    [one] { $pitch } نصف درجة
    [two] { $pitch } نصف درجة
    [few] { $pitch } أنصاف درجات
    [many] { $pitch } نصف درجة
   *[other] { $pitch } نصف درجة
}
player-playing-playlist = التشغيل من قائمة التشغيل
player-playing-album = التشغيل من الألبوم
player-playing-artist = التشغيل من الفنّان
player-playing-podcast = التشغيل من البودكاست
player-shuffle-on = التشغيل العشوائي مفعّل
player-shuffle-off = التشغيل العشوائي متوقف
player-repeat-off = التكرار متوقف
player-repeat-all = تكرار الكل
player-repeat-one = تكرار هذه الأغنية
player-hide-queue = إخفاء قائمة الانتظار
player-show-queue = إظهار قائمة الانتظار
player-play-item = تشغيل { $title }
player-pause-item = إيقاف { $title } مؤقتاً
player-next-song = الأغنية التالية
player-previous-song = الأغنية السابقة
player-play-next = التشغيل تالياً
player-start-radio = بدء محطة راديو
player-go-to-album = الانتقال إلى الألبوم
player-go-to-artist = الانتقال إلى الفنّان
player-sleep-timer = مؤقت النوم
player-sleep-off = متوقف
player-sleep-minutes = { $minutes } د
player-sleep-song-end = نهاية الأغنية
