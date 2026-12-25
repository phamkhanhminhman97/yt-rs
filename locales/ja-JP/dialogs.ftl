### Dialog titles, buttons and explanatory text.

dialog-clear-cache-title = キャッシュを削除しますか？
dialog-cache-freed-size = 空き容量が { $size } 増えます。
dialog-cache-frees-space = 空き容量が増えます。
dialog-delete-playlist-title = プレイリストを削除しますか？
dialog-delete-playlist = プレイリストを削除
dialog-delete-upload-title = アップロードした曲を削除しますか？
dialog-delete-upload = アップロードした曲を削除
# Before a theme that came by a link is downloaded. { $id }: the theme's ID in the link.
dialog-theme-link-title = このテーマをインストールしますか？
dialog-theme-link-body = Aeri がテーマギャラリーからテーマ { $id } をダウンロードし、それに切り替えます。
# { $name }: the installed theme's name.
dialog-theme-link-replace = 同じ ID のインストール済みテーマ { $name } を置き換えます。
dialog-theme-link-install = テーマをインストール
# A link to one of the themes Aeri comes with. { $name }: its name.
dialog-theme-switch-title = テーマを切り替えますか？
dialog-theme-switch-body = 内蔵テーマ { $name } に切り替えますか？
dialog-theme-switch = 切り替える
dialog-name = 名前
dialog-my-playlist = マイプレイリスト
dialog-search-playlists = プレイリストを検索
dialog-private-desc = 非公開 · 自分だけが閲覧できます
dialog-playlist-name = プレイリスト名
dialog-description = 説明
dialog-optional-description = 説明を追加（任意）
dialog-visibility = 公開設定
dialog-private = 非公開
dialog-unlisted = 限定公開
dialog-public = 公開
dialog-visibility-prompt = 現在の設定を維持します。公開範囲を変更する場合は選択してください。
dialog-turn-off = オフにする
dialog-stop-collaboration = 共同編集をオフにしますか？
dialog-stop-collaboration-desc = 共同編集者はプレイリストから削除されますが、共同編集者が追加した曲は残ります。
dialog-collaboration-allow = 共同編集者が曲を追加できます。
dialog-collaboration-allow-private = 共同編集者が曲を追加できるようになります。この非公開プレイリストは限定公開に変更されます。
dialog-new-collaborators = 新しい共同編集者を許可
dialog-new-collaborators-desc = オフにすると、招待リンクからの新規参加を停止します。
dialog-copy-invite = 招待リンクをコピー
dialog-invite-copied = 招待リンクをコピーしました。リンクを開いた人は曲を追加できます。
dialog-invite-instructions = 招待したい人にリンクを送ってください。YouTube Music から参加できます。
dialog-invites-off = 新しい共同編集者は参加できません。招待リンクを使うには「新しい共同編集者を許可」をオンにしてください。
dialog-collaborators = 共同編集者
dialog-no-collaborators = まだ誰も参加していません。
dialog-no-credits = YouTube Music にこのコンテンツのクレジットはありません。クレジットは曲にのみ対応しており、動画には表示されません。
dialog-credits-failed = クレジットを読み込めませんでした。
dialog-delete-playlist-body = 「{ $title }」を YouTube Music のライブラリから削除します。この操作は元に戻せません。
dialog-delete-upload-body = YouTube Music にアップロードした「{ $title }」を削除します。この操作は元に戻せません。
dialog-edit-playlist = プレイリストを編集
dialog-picture = 画像
dialog-change-picture = 画像を変更
dialog-remove-picture = 削除
dialog-add-duplicates-title = すでにプレイリストに入っています
dialog-add-duplicates-some = 一部の曲はすでに「{ $title }」に入っています。それでも追加しますか？
dialog-add-duplicates-body =
    { $count ->
        [one] 「{ $songs }」はすでに「{ $title }」に入っています。それでも追加しますか？
       *[other] { $more ->
            [0] 次の { $count } 曲はすでに「{ $title }」に入っています：{ $songs }。それでも追加しますか？
           *[other] 次の { $count } 曲はすでに「{ $title }」に入っています：{ $songs }、ほか { $more } 曲。それでも追加しますか？
        }
    }
dialog-add-anyway = それでも追加
dialog-skip-duplicates = 重複をスキップ

dialog-export-playlist = プレイリストをエクスポート
dialog-export-csv = CSV 形式で保存…
dialog-export-json = JSON 形式で保存…
dialog-export-extension = この形式では拡張子 .{ $extension } を使用してください。
