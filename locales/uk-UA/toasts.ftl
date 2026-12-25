### The short notices at the bottom of the window.

# After unliking several songs at once; Undo sits beside it.
likes-removed = { $count ->
    [one] Знято { $count } вподобайку
    [few] Знято { $count } вподобайки
    [many] Знято { $count } вподобайок
   *[other] Знято { $count } вподобайки
}

toast-lyrics-saved = Текст збережено
toast-lyrics-reset-failed = Не вдалося скинути текст
