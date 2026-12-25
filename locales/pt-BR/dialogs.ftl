### Dialog titles, buttons and explanatory text.

dialog-clear-cache-title = Limpar cache?
dialog-cache-freed-size = Isso libera { $size }.
dialog-cache-frees-space = Isso libera espaço.
dialog-delete-playlist-title = Excluir playlist?
dialog-delete-playlist = Excluir playlist
dialog-delete-upload-title = Excluir upload?
dialog-delete-upload = Excluir upload
# Before a theme that came by a link is downloaded. { $id }: the theme's ID in the link.
dialog-theme-link-title = Instalar este tema?
dialog-theme-link-body = O Aeri vai baixar o tema { $id } da galeria de temas e mudar para ele.
# { $name }: the installed theme's name.
dialog-theme-link-replace = Ele substitui o tema instalado { $name }, que tem o mesmo ID.
dialog-theme-link-install = Instalar tema
# A link to one of the themes Aeri comes with. { $name }: its name.
dialog-theme-switch-title = Mudar de tema?
dialog-theme-switch-body = Mudar para o tema incluído { $name }?
dialog-theme-switch = Mudar
dialog-name = Nome
dialog-my-playlist = Minha playlist
dialog-search-playlists = Pesquisar nas suas playlists
dialog-private-desc = Privada · só você pode ver
dialog-playlist-name = Nome da playlist
dialog-description = Descrição
dialog-optional-description = Adicione uma descrição opcional
dialog-visibility = Visibilidade
dialog-private = Privada
dialog-unlisted = Não listada
dialog-public = Pública
dialog-visibility-prompt = Sem alterações. Escolha quem pode ver a playlist.
dialog-turn-off = Desativar
dialog-stop-collaboration = Desativar colaboração?
dialog-stop-collaboration-desc = Os colaboradores serão removidos da playlist. As faixas que adicionaram ficam.
dialog-collaboration-allow = Colaboradores podem adicionar faixas.
dialog-collaboration-allow-private = Colaboradores podem adicionar faixas. A playlist privada se torna não listada.
dialog-new-collaborators = Permitir novos colaboradores
dialog-new-collaborators-desc = Desative para impedir novas entradas pelo link.
dialog-copy-invite = Copiar link de convite
dialog-invite-copied = Link copiado. Quem abrir pode adicionar faixas.
dialog-invite-instructions = Envie o link a quem quer convidar. A pessoa entra pelo YouTube Music.
dialog-invites-off = Novos colaboradores não podem entrar. Permita novos colaboradores para obter um link.
dialog-collaborators = Colaboradores
dialog-no-collaborators = Ninguém entrou ainda.
dialog-no-credits = O YouTube Music não tem créditos para esta. Só músicas têm, não vídeos.
dialog-credits-failed = Não foi possível carregar os créditos.
dialog-delete-playlist-body = “{ $title }” será removida da sua biblioteca do YouTube Music. Não é possível desfazer esta ação.
dialog-delete-upload-body = “{ $title }” será excluída dos seus uploads do YouTube Music. Não é possível desfazer esta ação.
dialog-edit-playlist = Editar playlist
dialog-picture = Imagem
dialog-change-picture = Alterar imagem
dialog-remove-picture = Remover
dialog-add-duplicates-title = Já está na playlist
dialog-add-duplicates-some = Algumas destas músicas já estão em “{ $title }”. Adicionar mesmo assim?
dialog-add-duplicates-body =
    { $count ->
        [one] “{ $songs }” já está em “{ $title }”. Adicionar mesmo assim?
       *[other] { $more ->
            [0] Estas { $count } músicas já estão em “{ $title }”: { $songs }. Adicionar mesmo assim?
           *[other] Estas { $count } músicas já estão em “{ $title }”: { $songs } e mais { $more }. Adicionar mesmo assim?
        }
    }
dialog-add-anyway = Adicionar mesmo assim
dialog-skip-duplicates = Pular repetidas
dialog-export-playlist = Exportar playlist
dialog-export-csv = Salvar como CSV…
dialog-export-json = Salvar como JSON…
dialog-export-extension = Use a extensão .{ $extension } para este formato.
