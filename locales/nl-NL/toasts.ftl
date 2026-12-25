### The short notices at the bottom of the window.

# After unliking several songs at once; Undo sits beside it.
likes-removed = { $count ->
    [one] { $count } like verwijderd
   *[other] { $count } likes verwijderd
}
