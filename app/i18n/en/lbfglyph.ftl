app-title = LBF Glyph
view-chars = Characters
view-fonts = Fonts
search-chars = Search characters by name (e.g. arrow, beh, smiling), code (U+06CC) or paste characters…
search-fonts = Filter fonts…
copy = Copy
copy-as = Copy as… ▾
which-fonts = Fonts with this character
sample-cue = Your own sample text…
use-font = Use in character map
install = Install font…
uninstall = Uninstall a font…
loading-names = Loading character names…
found = { $n ->
    [one] 1 character found
   *[other] { $count } characters found
}
blocks-count = { $count } Unicode blocks · double-click a character to copy it
fonts-count = { $n ->
    [one] 1 font
   *[other] { $count } fonts
}
fonts-with = { $n ->
    [one] 1 font has { $char }
   *[other] { $count } fonts have { $char }
}
copied = Copied { $text }
using-font = The character map now uses { $font }
installed = Installed for you: { $fonts }
not-copied = Not copied
uninstalled = Uninstalled: { $font }
no-user-fonts = No fonts are installed for this user only.
confirm-uninstall = Uninstall “{ $font }” for this user? The file goes to the Recycle Bin.
confirm-install = { $n ->
    [one] Install 1 font for this user?
   *[other] Install { $count } fonts for this user?
}
confirm-unlist = Uninstall “{ $font }” for this user? The file stays where it is, because it was not copied there by an installation or another entry uses it.
not-a-font = This is not a font file, or it is damaged.
already-installed = This font is already installed: { $font }
other-version = Another version of this font is already installed: { $font }. Uninstall it first.
font-changed = The list of fonts has changed in the meantime. Please try again.
file-stays = The font is no longer installed, but its file could not be deleted because a program still uses it: { $file }
