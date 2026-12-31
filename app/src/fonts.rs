// SPDX-License-Identifier: MIT
//! Installed font families, glyph coverage, and per-user font install/uninstall (no admin).

use lbf_i18n::{Arg, tr, tr_args};
use lbf_win::registry::{HKEY_CURRENT_USER, RegKey};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory, IDWriteGdiInterop};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_FONTCHANGE};
use windows::core::PCWSTR;

/// Font family names (no vertical "@" variants), sorted.
pub fn families() -> Vec<String> {
    unsafe extern "system" fn each(lf: *const LOGFONTW, _tm: *const TEXTMETRICW, _ty: u32, lp: LPARAM) -> i32 {
        // SAFETY: lp is our Vec during EnumFontFamiliesExW; lf is valid for the callback.
        unsafe {
            let v = &mut *(lp.0 as *mut Vec<String>);
            let name = lbf_win::from_wide(&(*lf).lfFaceName);
            if !name.starts_with('@') {
                v.push(name);
            }
        }
        1
    }
    let mut v: Vec<String> = Vec::new();
    // SAFETY: screen DC for enumeration, released below.
    unsafe {
        let dc = GetDC(None);
        let lf = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        EnumFontFamiliesExW(dc, &lf, Some(each), LPARAM(&mut v as *mut _ as isize), 0);
        ReleaseDC(None, dc);
    }
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    v
}

pub fn make_font(face: &str, px: i32) -> HFONT {
    let w = lbf_win::wide(face);
    // SAFETY: plain GDI object creation; callers delete it.
    unsafe { CreateFontW(-px, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, PCWSTR(w.as_ptr())) }
}

/// Families that have a glyph for `cp`.
pub fn families_with(cp: u32, families: &[String]) -> Vec<String> {
    // SAFETY: DirectWrite objects local to this call; memory DC, and each font is selected, tested and deleted.
    unsafe {
        let gdi: Option<IDWriteGdiInterop> = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED).and_then(|f| f.GetGdiInterop()).ok();
        // Characters above U+FFFF are out of reach for GDI, so DirectWrite answers. It does not know the old bitmap fonts.
        let by_dwrite = |f: &str| -> Option<bool> {
            let mut lf = LOGFONTW { lfHeight: -16, lfWeight: 400, lfCharSet: DEFAULT_CHARSET, ..Default::default() };
            for (d, c) in lf.lfFaceName.iter_mut().take(31).zip(f.encode_utf16()) {
                *d = c;
            }
            let font = gdi.as_ref()?.CreateFontFromLOGFONT(&lf).ok()?;
            Some(font.HasCharacter(cp).ok()?.as_bool())
        };
        let dc = CreateCompatibleDC(None);
        let by_gdi = |f: &str| -> bool {
            let Ok(u) = u16::try_from(cp) else { return false };
            let font = make_font(f, 16);
            let old = SelectObject(dc, HGDIOBJ(font.0));
            let mut idx = [0u16; 1];
            let n = GetGlyphIndicesW(dc, PCWSTR([u, 0].as_ptr()), 1, idx.as_mut_ptr(), GGI_MARK_NONEXISTING_GLYPHS);
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(font.0));
            n != u32::MAX && idx[0] != 0xFFFF
        };
        let out = families.iter().filter(|f| by_dwrite(f).unwrap_or_else(|| by_gdi(f))).cloned().collect();
        let _ = DeleteDC(dc);
        out
    }
}

/// Tells running programs to refresh their font lists.
pub fn notify_font_change() {
    // SAFETY: standard broadcast.
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_FONTCHANGE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
    }
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize)
}
fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16_at(b, i)? << 16 | u16_at(b, i + 2)?)
}

/// The full names of the fonts in a TrueType/OpenType file or collection; None if it is not one, or damaged.
fn font_names(b: &[u8]) -> Option<Vec<String>> {
    let starts: Vec<usize> = if b.starts_with(b"ttcf") { (0..u32_at(b, 8)?.min(256)).map(|i| u32_at(b, 12 + i * 4)).collect::<Option<_>>()? } else { vec![0] };
    let mut out = Vec::new();
    for at in starts {
        if ![&[0, 1, 0, 0][..], b"OTTO", b"true"].contains(&b.get(at..at + 4)?) {
            return None;
        }
        let (mut names, mut needed) = (None, 0);
        for i in 0..u16_at(b, at + 4)? {
            let rec = at + 12 + i * 16;
            let (off, len) = (u32_at(b, rec + 8)?, u32_at(b, rec + 12)?);
            // Every table has to be there completely: a file cut off by a broken download is no font.
            let table = b.get(off..off.checked_add(len)?)?;
            match b.get(rec..rec + 4)? {
                b"name" => names = Some(table),
                b"cmap" | b"head" | b"maxp" => needed += 1,
                _ => {}
            }
        }
        if needed < 3 {
            return None;
        }
        out.push(full_name(names?)?);
    }
    (!out.is_empty()).then_some(out)
}

/// The full font name (id 4), in English if there is one, else the family (id 1).
fn full_name(t: &[u8]) -> Option<String> {
    let strings = u16_at(t, 4)?;
    let mut best: Option<(u32, String)> = None;
    for i in 0..u16_at(t, 2)? {
        let r = 6 + i * 12;
        let (platform, lang, id) = (u16_at(t, r)?, u16_at(t, r + 4)?, u16_at(t, r + 6)?);
        let Some(raw) = t.get(strings + u16_at(t, r + 10)?..).and_then(|s| s.get(..u16_at(t, r + 8)?)) else { continue };
        let rank = match (id, platform, lang) {
            (4, 3, 0x409) => 6,
            (4, 0 | 3, _) => 5,
            (4, 1, _) => 4,
            (1, 3, 0x409) => 3,
            (1, 0 | 3, _) => 2,
            (1, 1, _) => 1,
            _ => continue,
        };
        let s: String = if platform == 1 {
            raw.iter().map(|c| *c as char).collect()
        } else {
            char::decode_utf16(raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c))).map(|c| c.unwrap_or('\u{FFFD}')).collect()
        };
        let s: String = s.chars().filter(|c| !c.is_control()).take(200).collect();
        if !s.trim().is_empty() && best.as_ref().is_none_or(|b| b.0 < rank) {
            best = Some((rank, s.trim().to_string()));
        }
    }
    best.map(|b| b.1)
}

/// Fonts of one user: the registry list, the folder of the files, and whether Windows is told (not in tests).
pub struct Store {
    key: String,
    dir: PathBuf,
    live: bool,
}

fn text(e: std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or(&s).to_string()
}

impl Store {
    /// The place Windows itself uses for fonts installed without administrator rights.
    pub fn user() -> Store {
        Store {
            key: r"Software\Microsoft\Windows NT\CurrentVersion\Fonts".into(),
            dir: PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Fonts"),
            live: true,
        }
    }

    /// Installed fonts: (registry value name, file).
    pub fn list(&self) -> Vec<(String, PathBuf)> {
        let Ok(Some(k)) = RegKey::open(HKEY_CURRENT_USER, &self.key) else { return vec![] };
        k.value_names().into_iter().filter_map(|n| k.get_string(&n).ok().flatten().map(|p| (n, self.dir.join(p)))).collect()
    }

    /// Installs a .ttf/.otf/.ttc for the current user only and returns its name. Never replaces another font.
    pub fn install(&self, src: &Path) -> Result<String, String> {
        let bytes = std::fs::read(src).map_err(text)?;
        let names = font_names(&bytes).ok_or_else(|| tr("not-a-font"))?.join(" & ");
        let kind = if bytes.starts_with(b"OTTO") { "OpenType" } else { "TrueType" };
        let value = format!("{names} ({kind})");
        let same = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(p).is_ok_and(|b| b == bytes);
        for (n, p) in self.list() {
            if same(&p) {
                return Err(tr_args("already-installed", &[("font", Arg::from(n))]));
            }
            if n.to_lowercase() == value.to_lowercase() && p.exists() {
                return Err(tr_args("other-version", &[("font", Arg::from(n))]));
            }
        }
        std::fs::create_dir_all(&self.dir).map_err(text)?;
        let (dst, ours) = self.place(src, &bytes, same)?;
        let undo = || {
            if ours {
                let _ = std::fs::remove_file(&dst);
            }
        };
        let w = lbf_win::wide::wide_path(&dst);
        // SAFETY: valid path.
        if self.live && unsafe { AddFontResourceW(PCWSTR(w.as_ptr())) } == 0 {
            undo();
            return Err(tr("not-a-font"));
        }
        if let Err(e) = RegKey::create(HKEY_CURRENT_USER, &self.key).and_then(|k| k.set_string(&value, &dst.to_string_lossy())) {
            if self.live {
                // SAFETY: valid path.
                let _ = unsafe { RemoveFontResourceW(PCWSTR(w.as_ptr())) };
            }
            undo();
            return Err(e.message());
        }
        Ok(names)
    }

    /// Writes the file under a free name; true if it was created here.
    fn place(&self, src: &Path, bytes: &[u8], same: impl Fn(&Path) -> bool) -> Result<(PathBuf, bool), String> {
        let stem = src.file_stem().unwrap_or_default().to_string_lossy();
        let ext = src.extension().unwrap_or_default().to_string_lossy();
        for n in 0..1000 {
            let dst = self.dir.join(if n == 0 { format!("{stem}.{ext}") } else { format!("{stem}_{n}.{ext}") });
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&dst) {
                Ok(mut f) => {
                    let r = f.write_all(bytes);
                    drop(f);
                    return r.map(|_| (dst.clone(), true)).map_err(|e| {
                        let _ = std::fs::remove_file(&dst);
                        text(e)
                    });
                }
                // Left over from before.
                Err(_) if same(&dst) => return Ok((dst, false)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(text(e)),
            }
        }
        Err(text(std::io::ErrorKind::AlreadyExists.into()))
    }

    /// True if the file of an installed font is a copy in the font folder that no other entry uses. Other programs also
    /// register fonts that lie in folders of their own: those files are not ours to delete.
    pub fn owns(&self, value: &str, file: &Path) -> bool {
        let real = |p: &Path| std::fs::canonicalize(p).ok();
        let Some(f) = real(file) else { return false };
        real(&self.dir).is_some_and(|d| f.parent() == Some(&d)) && !self.list().iter().any(|(n, p)| n != value && real(p).as_ref() == Some(&f))
    }

    /// Takes a font out of the list; `delete` gets the file if it is ours. The error says what did not work.
    pub fn uninstall(&self, value: &str, file: &Path, delete: impl Fn(&Path) -> bool) -> Result<(), String> {
        if !self.list().iter().any(|(n, p)| n == value && p == file) {
            return Err(tr("font-changed"));
        }
        let ours = self.owns(value, file);
        RegKey::create(HKEY_CURRENT_USER, &self.key).and_then(|k| k.delete_value(value)).map_err(|e| e.message())?;
        if self.live {
            let w = lbf_win::wide::wide_path(file);
            // Loaded once per installation; more than that only if a program loaded it again.
            for _ in 0..10 {
                // SAFETY: valid path.
                if !unsafe { RemoveFontResourceW(PCWSTR(w.as_ptr())) }.as_bool() {
                    break;
                }
            }
        }
        if ours && !delete(file) {
            return Err(tr_args("file-stays", &[("file", Arg::from(lbf_i18n::ltr(&file.display().to_string())))]));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with the parts of a font that are looked at (never given to Windows).
    fn font(full: &str, filler: usize) -> Vec<u8> {
        let s: Vec<u8> = full.encode_utf16().flat_map(|c| c.to_be_bytes()).collect();
        let mut name = vec![0, 0, 0, 1, 0, 18, 0, 3, 0, 1, 4, 9, 0, 4];
        name.extend((s.len() as u16).to_be_bytes());
        name.extend([0, 0]);
        name.extend(s);
        let tables: [(&[u8], Vec<u8>); 4] = [(b"cmap", vec![1; filler]), (b"head", vec![2; 54]), (b"maxp", vec![3; 6]), (b"name", name)];
        let mut b = vec![0, 1, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0];
        let mut off = 12 + 16 * 4;
        for (t, d) in &tables {
            b.extend(*t);
            b.extend([0; 4]);
            b.extend((off as u32).to_be_bytes());
            b.extend((d.len() as u32).to_be_bytes());
            off += d.len();
        }
        tables.iter().for_each(|t| b.extend(&t.1));
        b
    }

    /// A made-up user: a scratch key and folder.
    fn store(name: &str) -> (Store, PathBuf) {
        let base = std::env::temp_dir().join(format!("lbf-glyph-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let key = format!(r"Software\LBF Tools\Test\glyph-{name}-{}", std::process::id());
        (Store { key, dir: base.join("Fonts"), live: false }, base)
    }
    fn clean(s: &Store, base: &Path) {
        lbf_win::registry::delete_tree(HKEY_CURRENT_USER, &s.key).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn names_of_font_files() {
        assert_eq!(font_names(&font("Vazir Bold", 9)), Some(vec!["Vazir Bold".to_string()]));
        let whole = font("Vazir Bold", 9);
        for n in 0..whole.len() {
            assert_eq!(font_names(&whole[..n]), None, "{n}");
        }
        for bad in [&b""[..], b"not a font at all", b"ttcf\0\x01\0\0\0\0\0\0", b"ttcf\0\x01\0\0\xFF\xFF\xFF\xFF\0\0\0\0"] {
            assert_eq!(font_names(bad), None);
        }
        // Real ones, only read.
        let dir = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("Fonts");
        if let Ok(b) = std::fs::read(dir.join("arialbd.ttf")) {
            assert_eq!(font_names(&b), Some(vec!["Arial Bold".to_string()]));
        }
        if let Ok(b) = std::fs::read(dir.join("cambria.ttc")) {
            assert_eq!(font_names(&b), Some(vec!["Cambria".to_string(), "Cambria Math".to_string()]));
        }
    }

    #[test]
    fn installing_never_replaces_another_font() {
        let (s, base) = store("install");
        let src = |dir: &str, b: &[u8]| {
            let p = base.join(dir).join("Regular.ttf");
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b).unwrap();
            p
        };
        let (one, two) = (src("one", &font("One Regular", 10)), src("two", &font("Two Regular", 20)));
        assert_eq!(s.install(&one).unwrap(), "One Regular");
        // Same file name, another font: both stay.
        assert_eq!(s.install(&two).unwrap(), "Two Regular");
        let mut l = s.list();
        l.sort();
        assert_eq!(l, [("One Regular (TrueType)".into(), s.dir.join("Regular.ttf")), ("Two Regular (TrueType)".into(), s.dir.join("Regular_1.ttf"))]);
        assert_eq!(std::fs::read(s.dir.join("Regular.ttf")).unwrap(), font("One Regular", 10));
        // A damaged file of the same name, the same font again, another version, the installed file itself: nothing changes.
        let damaged = src("bad", &font("One Regular", 10)[..60]);
        let newer = src("new", &font("One Regular", 11));
        for p in [&damaged, &one, &newer, &s.dir.join("Regular.ttf"), &base.join("missing.ttf")] {
            assert!(s.install(p).is_err(), "{}", p.display());
        }
        assert_eq!(s.list().len(), 2);
        assert_eq!(std::fs::read(s.dir.join("Regular.ttf")).unwrap(), font("One Regular", 10));
        assert_eq!(std::fs::read_dir(&s.dir).unwrap().count(), 2);
        clean(&s, &base);
    }

    #[test]
    fn uninstalling_takes_only_that_font() {
        let (s, base) = store("uninstall");
        let gone = |p: &Path| std::fs::remove_file(p).is_ok();
        for n in ["Vazir", "Vazir Bold"] {
            std::fs::write(base.join(format!("{n}.ttf")), font(n, n.len())).unwrap();
            s.install(&base.join(format!("{n}.ttf"))).unwrap();
        }
        // Registered by another program from its own folder; and two entries for one file.
        let foreign = base.join("Foreign.ttf");
        std::fs::write(&foreign, font("Foreign", 3)).unwrap();
        let k = RegKey::create(HKEY_CURRENT_USER, &s.key).unwrap();
        k.set_string("Foreign (TrueType)", &foreign.to_string_lossy()).unwrap();
        k.set_string("Vazir again", "Vazir.ttf").unwrap();
        let file = |n: &str| s.dir.join(format!("{n}.ttf"));
        assert!(s.uninstall("Vazir (TrueType)", &file("Vazir Bold"), gone).is_err());
        s.uninstall("Foreign (TrueType)", &foreign, gone).unwrap();
        assert!(foreign.exists());
        s.uninstall("Vazir (TrueType)", &file("Vazir"), gone).unwrap();
        assert!(file("Vazir").exists(), "still used by the other entry");
        s.uninstall("Vazir again", &file("Vazir"), gone).unwrap();
        assert!(!file("Vazir").exists());
        assert_eq!(s.list(), [("Vazir Bold (TrueType)".into(), file("Vazir Bold"))]);
        // A file in use is reported, not hidden.
        assert!(s.uninstall("Vazir Bold (TrueType)", &file("Vazir Bold"), |_| false).is_err());
        assert!(s.list().is_empty() && file("Vazir Bold").exists());
        clean(&s, &base);
    }

    #[test]
    fn coverage_above_ffff() {
        let all = families();
        let has = |cp: u32, f: &str| families_with(cp, std::slice::from_ref(&f.to_string())).len() == 1;
        if all.iter().any(|f| f == "Segoe UI Emoji") {
            assert!(has(0x1F600, "Segoe UI Emoji"));
        }
        if all.iter().any(|f| f == "Arial") && all.iter().any(|f| f == "Wingdings") {
            assert!(has(0x628, "Arial") && !has(0x1F600, "Arial"));
            // Wingdings has pictures in the places of letters, but no letters.
            assert!(!has(0x628, "Wingdings"));
        }
    }
}
