### Dialog titles, buttons and explanatory text.

dialog-clear-cache-title = Cache wissen?
dialog-cache-freed-size = Dit maakt { $size } vrij.
dialog-cache-frees-space = Dit maakt ruimte vrij.
dialog-delete-playlist-title = Afspeellijst verwijderen?
dialog-delete-playlist = Afspeellijst verwijderen
dialog-delete-upload-title = Upload verwijderen?
dialog-delete-upload = Upload verwijderen
# Before a theme that came by a link is downloaded. { $id }: the theme's ID in the link.
dialog-theme-link-title = Dit thema installeren?
dialog-theme-link-body = Aeri downloadt het thema { $id } uit de themagalerij en schakelt ernaartoe.
# { $name }: the installed theme's name.
dialog-theme-link-replace = Het vervangt je geïnstalleerde thema { $name }, dat dezelfde ID heeft.
dialog-theme-link-install = Thema installeren
# A link to one of the themes Aeri comes with. { $name }: its name.
dialog-theme-switch-title = Van thema wisselen?
dialog-theme-switch-body = Overschakelen naar het meegeleverde thema { $name }?
dialog-theme-switch = Wisselen
dialog-name = Naam
dialog-my-playlist = Mijn afspeellijst
dialog-search-playlists = Zoek in je afspeellijsten
dialog-private-desc = Privé · alleen zichtbaar voor jou
dialog-playlist-name = Naam afspeellijst
dialog-description = Beschrijving
dialog-optional-description = Voeg een optionele beschrijving toe
dialog-visibility = Zichtbaarheid
dialog-private = Privé
dialog-unlisted = Verborgen
dialog-public = Openbaar
dialog-visibility-prompt = Ongewijzigd. Kies wie de afspeellijst mag zien.
dialog-turn-off = Uitschakelen
dialog-stop-collaboration = Samenwerking uitschakelen?
dialog-stop-collaboration-desc = Medewerkers worden uit de afspeellijst verwijderd. Hun nummers blijven staan.
dialog-collaboration-allow = Medewerkers kunnen nummers toevoegen.
dialog-collaboration-allow-private = Medewerkers kunnen nummers toevoegen. De privéafspeellijst wordt verborgen.
dialog-new-collaborators = Nieuwe medewerkers toestaan
dialog-new-collaborators-desc = Schakel uit om te voorkomen dat nieuwe mensen via de link meedoen.
dialog-copy-invite = Uitnodigingslink kopiëren
dialog-invite-copied = Link gekopieerd. Wie hem opent, kan nummers toevoegen.
dialog-invite-instructions = Stuur de link naar wie je wilt uitnodigen. Ze doen mee via YouTube Music.
dialog-invites-off = Nieuwe medewerkers kunnen niet meedoen. Sta nieuwe medewerkers toe voor een uitnodigingslink.
dialog-collaborators = Medewerkers
dialog-no-collaborators = Er doet nog niemand mee.
dialog-no-credits = YouTube Music heeft hier geen credits voor. Alleen nummers hebben ze, geen video’s.
dialog-credits-failed = Kan de credits niet laden.
dialog-delete-playlist-body = ‘{ $title }’ wordt uit je YouTube Music-bibliotheek verwijderd. Dit kan niet ongedaan worden gemaakt.
dialog-delete-upload-body = ‘{ $title }’ wordt uit je YouTube Music-uploads verwijderd. Dit kan niet ongedaan worden gemaakt.
dialog-edit-playlist = Afspeellijst bewerken
dialog-picture = Afbeelding
dialog-change-picture = Afbeelding wijzigen
dialog-remove-picture = Verwijderen
dialog-add-duplicates-title = Staat al in de afspeellijst
dialog-add-duplicates-some = Een deel van deze nummers staat al in ‘{ $title }’. Toch toevoegen?
dialog-add-duplicates-body =
    { $count ->
        [one] ‘{ $songs }’ staat al in ‘{ $title }’. Toch toevoegen?
       *[other] { $more ->
            [0] Deze { $count } nummers staan al in ‘{ $title }’: { $songs }. Toch toevoegen?
           *[other] Deze { $count } nummers staan al in ‘{ $title }’: { $songs } en nog { $more }. Toch toevoegen?
        }
    }
dialog-add-anyway = Toch toevoegen
dialog-skip-duplicates = Duplicaten overslaan
dialog-export-playlist = Afspeellijst exporteren
dialog-export-csv = Opslaan als CSV…
dialog-export-json = Opslaan als JSON…
dialog-export-extension = Gebruik de bestandsextensie .{ $extension } voor dit formaat.
