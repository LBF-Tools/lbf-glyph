# Changelog

## 0.1.0 — unreleased

- Characters: all Unicode blocks (system ICU), glyph grid in any font, name/code search, details, copy and copy-as (U+, HTML, JS, Rust, C, UTF-8/16), fonts-with-this-character.
- Fonts: family list with filter, multi-script preview with custom text and size, per-user install (also by drag and drop) and uninstall.
- English and Persian UI.
- Checked before the first release (2027-01-01), fixed:
  - installing a font file with the name of an installed one replaced that font, and if the new file was damaged, deleted it;
  - uninstalling put the file into the Recycle Bin even if it lay in a folder of another program, or another entry used it;
  - failures of installing (by drag and drop) and uninstalling were not shown; the same font could be installed twice;
  - in the Persian UI, brackets and other paired characters were drawn as their mirror image: "(" looked like ")";
  - "Fonts with this character" found nothing for emoji and all others above U+FFFF, and the font list then stayed filtered for good;
  - words like "face" or "bed" were only taken as codes; a single letter or digit, an emoji of several parts and invisible
    characters could not be pasted; surrogates and private use characters left the old result standing;
  - the search stopped at 5000 results and said that these were all;
  - C escapes below U+00A0 (`\u0041` is an error in C) and HTML references that browsers read as another character (U+0080 to U+009F);
  - the grid was empty after making the window larger at the end of a list; a double-click in the empty strip under it copied a hidden character;
  - a click on a block did nothing while something was searched; "Copied" was shown even if copying failed.
- Not yet: variable-font axes, OpenType feature inspector, side-by-side comparison, emoji skin tones.
