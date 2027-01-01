# LBF Glyph

**Character map and font viewer** — part of [LBF Tools](https://github.com/LBF-Tools).

[فارسی](README.fa.md)

**Characters**
- All ~320 Unicode blocks (private use characters only by their code) with a large, scrollable glyph grid in any installed font.
- **Search by name** (`arrow double`, `farsi yeh`, `smiling`), by code (`U+06CC`, `1F600`) or by pasting characters, also
  invisible ones.
- Details: name, code point, block, category; **double-click to copy**, or *Copy as…* `U+`, HTML entity, JS / Rust / C
  escapes, UTF-8 and UTF-16 bytes.
- **Fonts with this character** lists every installed family that can show it.

**Fonts**
- All installed families with a filter and a preview in Latin, Persian, Arabic, Cyrillic, Greek, CJK and Devanagari, plus
  your own text, at any size.
- **Install fonts for yourself** (no administrator rights; drag font files onto the window) and uninstall them again
  (to the Recycle Bin). Another font is never replaced, and damaged files are refused.

Character data comes from the ICU library built into Windows 10 (1903+) and 11 — nothing is bundled.

## Install

Portable: download the zip from [Releases](https://github.com/LBF-Tools/lbf-glyph/releases), extract it anywhere and run
`lbfglyph.exe`. The program is not signed yet, so Windows SmartScreen may warn on first start; `SHA256SUMS` on the release
page lets you check the download.

## Uninstall

1. Fonts you installed with it stay. To remove one, use **Uninstall a font…** first.
2. Close the program and delete the folder you extracted it to.
3. To delete your settings and data too, delete `%APPDATA%\LBF\glyph` and `%LOCALAPPDATA%\LBF\glyph`, as far as they exist.

With a file named `portable` next to the program, its data is in the `data` folder there instead. Preferences shared by all LBF
tools are in `%APPDATA%\LBF\common.toml`.

[Code signing policy](https://github.com/LBF-Tools/.github/blob/main/CODE_SIGNING.md) · [Privacy](https://github.com/LBF-Tools/.github/blob/main/PRIVACY.md)

MIT License.
