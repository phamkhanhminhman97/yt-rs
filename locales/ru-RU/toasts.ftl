### The short notices at the bottom of the window.

# After unliking several songs at once; Undo sits beside it.
likes-removed = { $count ->
    [one] Снят { $count } лайк
    [few] Снято { $count } лайка
    [many] Снято { $count } лайков
   *[other] Снято { $count } лайка
}
