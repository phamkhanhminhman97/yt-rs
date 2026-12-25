### Dialog titles, buttons and explanatory text.

dialog-clear-cache-title = Clear cache?
dialog-cache-freed-size = This frees up { $size }.
dialog-cache-frees-space = This frees up space.
dialog-delete-playlist-title = Delete playlist?
dialog-delete-playlist = Delete playlist
dialog-delete-upload-title = Delete upload?
dialog-delete-upload = Delete upload
# Before a theme that came by a link is downloaded. { $id }: the theme's ID in the link.
dialog-theme-link-title = Install this theme?
dialog-theme-link-body = Aeri will download the theme { $id } from the theme gallery and switch to it.
# { $name }: the installed theme's name.
dialog-theme-link-replace = It replaces your installed theme { $name }, which has the same ID.
dialog-theme-link-install = Install theme
# A link to one of the themes Aeri comes with. { $name }: its name.
dialog-theme-switch-title = Switch theme?
dialog-theme-switch-body = Switch to the built-in theme { $name }?
dialog-theme-switch = Switch
# After a launch, when installed themes have a newer version. { $name }: the theme's name.
dialog-theme-update-title = Update { $name }?
dialog-theme-update-body = A new version of this theme is out. Your settings stay as they are.
# { $text }: what the theme's creator wrote about the new version.
dialog-theme-update-changelog = What's new: { $text }
dialog-theme-updates-title = Theme updates
dialog-theme-update = Update
dialog-theme-update-all = Update all
dialog-theme-updates-later = Not now
# In place of a theme's Update button.
dialog-theme-updating = Updating…
dialog-theme-updated = Updated
dialog-name = Name
dialog-my-playlist = My playlist
dialog-search-playlists = Search your playlists
dialog-private-desc = Private · only you can see it
dialog-playlist-name = Playlist name
dialog-description = Description
dialog-optional-description = Add an optional description
dialog-visibility = Visibility
dialog-private = Private
dialog-unlisted = Unlisted
dialog-public = Public
dialog-visibility-prompt = Unchanged. Pick one to change who can see it.
dialog-turn-off = Turn off
dialog-stop-collaboration = Turn off collaboration?
dialog-stop-collaboration-desc = Collaborators will be removed from the playlist. Songs they added stay.
dialog-collaboration-allow = Collaborators can add songs.
dialog-collaboration-allow-private = Collaborators can add songs. Makes this private playlist unlisted.
dialog-new-collaborators = Allow new collaborators
dialog-new-collaborators-desc = Turn off to stop new people joining with the link.
dialog-copy-invite = Copy invite link
dialog-invite-copied = Invite link copied. Whoever opens it can add songs.
dialog-invite-instructions = Send the link to the people you want to add. They join from YouTube Music.
dialog-invites-off = New collaborators can't join. Turn on Allow new collaborators for an invite link.
dialog-collaborators = Collaborators
dialog-no-collaborators = No one has joined yet.
dialog-no-credits = YouTube Music has no credits for this one. Only songs have them, not videos.
dialog-credits-failed = Couldn't load the credits.
dialog-delete-playlist-body = “{ $title }” will be removed from your YouTube Music library. This can't be undone.
dialog-delete-upload-body = “{ $title }” is deleted from your YouTube Music uploads. This can't be undone.
dialog-edit-playlist = Edit playlist
dialog-picture = Picture
dialog-change-picture = Change picture
dialog-remove-picture = Remove
dialog-add-duplicates-title = Already in the playlist
dialog-add-duplicates-some = Some of these songs are already in “{ $title }”. Add them anyway?
dialog-add-duplicates-body =
    { $count ->
        [one] “{ $songs }” is already in “{ $title }”. Add it anyway?
       *[other] { $more ->
            [0] These { $count } songs are already in “{ $title }”: { $songs }. Add them anyway?
           *[other] These { $count } songs are already in “{ $title }”: { $songs } and { $more } more. Add them anyway?
        }
    }
dialog-add-anyway = Add anyway
dialog-skip-duplicates = Skip duplicates

dialog-export-playlist = Export playlist
dialog-export-csv = Save as CSV…
dialog-export-json = Save as JSON…
dialog-export-extension = Use the .{ $extension } file extension for this format.
