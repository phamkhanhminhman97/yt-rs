### The short notices at the bottom of the window.

# After unliking several songs at once; Undo sits beside it.
likes-removed = { $count ->
    [one] Rimosso { $count } «Mi piace»
   *[other] Rimossi { $count } «Mi piace»
}
