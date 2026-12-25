### App interface.

status-upload-complete = Upload abgeschlossen ({ $count }). Die Verarbeitung durch YouTube Music kann eine Minute dauern.
status-upload-failed = Upload fehlgeschlagen: { $details }
status-upload-partial = Hochgeladen: { $count }. Fehlgeschlagen: { $details }
status-upload-duplicate = { $name } (bereits in deinen Uploads)
status-waiting-transfer = Warte auf die Übertragung zu den gelikten Titeln…
status-liking-progress = Likes werden gesetzt: { $done } von { $total }…
status-unliking-progress = Likes werden entfernt: { $done } von { $total }…
status-playlist-created = Playlist erstellt
status-new-playlist-tracks = Zur neuen Playlist hinzugefügt: { $count }
status-playlist-added = Zur Playlist hinzugefügt
status-added-playlists =
    { $count ->
        [one] Zur Playlist hinzugefügt
       *[other] Zu { $count } Playlists hinzugefügt
    }
status-removed-playlists =
    { $count ->
        [one] Aus Playlist entfernt
       *[other] Aus { $count } Playlists entfernt
    }
status-playlist-updated = Playlist aktualisiert
status-playlists-updated = Playlists aktualisiert
status-picture-unreadable = Das Bild konnte nicht gelesen werden. Versuche ein JPEG, PNG oder WebP.
status-playlist-sorted = Playlist sortiert
status-playlist-sort-failed = Playlist konnte nicht sortiert werden
status-playlist-move-failed = YouTube Music hat die Verschiebung nicht übernommen
status-library-saved = In der Mediathek gespeichert
status-library-removed = Aus der Mediathek entfernt
status-speed-dial-pinned = An „Erneut anhören“ angeheftet
status-speed-dial-unpinned = Von „Erneut anhören“ gelöst
status-hidden-from-sidebar = Aus der Seitenleiste ausgeblendet. Über das Menü unter Mediathek › Playlists wieder anzeigen.
status-unsubscribed = Abo beendet
status-subscribe-failed = Abonnieren fehlgeschlagen
status-unsubscribe-failed = Abo konnte nicht beendet werden
status-like-success = Likes gesetzt: { $count }
status-like-refused = YouTube Music hat die Änderung nicht übernommen. Versuche es später erneut.
status-refused-count = Von YouTube Music abgelehnt: { $count }
status-removed-liked = Aus gelikten Titeln entfernt
status-play-premium = „{ $title }“ erfordert YouTube Music Premium
status-play-sign-in = Melde dich an, um „{ $title }“ abzuspielen
status-age-restricted = altersbeschränkt
status-upload-premium = hochgeladene Titel brauchen in dieser App vorerst YouTube Music Premium
status-songs = { $count } Titel
status-episodes = { $count ->
    [one] { $count } Folge
   *[other] { $count } Folgen
}
# { $shown } is { $count } written short: "1.2M".
status-plays = { $count ->
    [one] { $shown } Wiedergabe
   *[other] { $shown } Wiedergaben
}
status-subscribers = { $count ->
    [one] { $shown } Abonnent
   *[other] { $shown } Abonnenten
}
status-monthly-audience = { $count ->
    [one] { $shown } monatlicher Hörer
   *[other] { $shown } monatliche Hörer
    }
status-resumed-at = Es geht weiter, wo du warst, bei { $time }
status-settings-exported = Einstellungen exportiert
status-settings-export-failed = Die Einstellungen konnten nicht exportiert werden: { $error }
status-settings-imported = Einstellungen importiert. Neustart…
status-settings-not-a-settings-file = Das ist keine Einstellungsdatei dieser App, oder sie ist beschädigt. Nichts wurde geändert.
status-settings-from-newer-app = Diese Einstellungen stammen von einer neueren Version der App. Aktualisiere sie zuerst. Nichts wurde geändert.
status-settings-file-empty = Diese Einstellungsdatei enthält keine Einstellungen. Nichts wurde geändert.
status-settings-file-unreadable = Diese Datei konnte nicht gelesen werden. Nichts wurde geändert.
status-settings-bad-value = Diese Einstellungsdatei hat einen Wert, den die App für „{ $setting }“ nicht verwenden kann. Nichts wurde geändert.
