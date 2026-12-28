// SPDX-License-Identifier: MIT
//! Installed font families, glyph coverage, and per-user font install/uninstall (no admin).

use lbf_win::registry::{HKEY_CURRENT_USER, RegKey};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_FONTCHANGE};
use windows::core::{BOOL, PCWSTR};

const USER_FONTS_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";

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

/// Families that have a glyph for `cp` (BMP characters; checked with GDI glyph indices).
pub fn families_with(cp: u32, families: &[String]) -> Vec<String> {
    let Ok(u) = u16::try_from(cp) else { return vec![] };
    let mut out = Vec::new();
    // SAFETY: memory DC; each font is selected, tested and deleted.
    unsafe {
        let dc = CreateCompatibleDC(None);
        for f in families {
            let font = make_font(f, 16);
            let old = SelectObject(dc, HGDIOBJ(font.0));
            let mut idx = [0u16; 1];
            if GetGlyphIndicesW(dc, PCWSTR([u, 0].as_ptr()), 1, idx.as_mut_ptr(), GGI_MARK_NONEXISTING_GLYPHS) != u32::MAX && idx[0] != 0xFFFF {
                out.push(f.clone());
            }
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
        let _ = DeleteDC(dc);
    }
    out
}

fn notify_font_change() {
    // SAFETY: standard broadcast so running apps refresh their font lists.
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_FONTCHANGE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
    }
}

fn user_font_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Fonts")
}

/// Installs a .ttf/.otf/.ttc for the current user only (as Windows does without admin).
pub fn install_for_user(src: &Path) -> Result<String, String> {
    let dir = user_font_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = src.file_name().ok_or("no file name")?;
    let dst = dir.join(file);
    std::fs::copy(src, &dst).map_err(|e| e.to_string())?;
    let w = lbf_win::wide::wide_path(&dst);
    // SAFETY: valid path.
    if unsafe { AddFontResourceW(PCWSTR(w.as_ptr())) } == 0 {
        let _ = std::fs::remove_file(&dst);
        return Err("not a valid font file".into());
    }
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = if src.extension().is_some_and(|e| e.eq_ignore_ascii_case("otf")) { "OpenType" } else { "TrueType" };
    let value = format!("{stem} ({kind})");
    RegKey::create(HKEY_CURRENT_USER, USER_FONTS_KEY).and_then(|k| k.set_string(&value, &dst.display().to_string())).map_err(|e| e.message())?;
    notify_font_change();
    Ok(stem)
}

/// Fonts installed for this user: (registry value name, file).
pub fn user_fonts() -> Vec<(String, PathBuf)> {
    let Ok(Some(k)) = RegKey::open(HKEY_CURRENT_USER, USER_FONTS_KEY) else { return vec![] };
    k.value_names().into_iter().filter_map(|n| k.get_string(&n).ok().flatten().map(|p| (n, PathBuf::from(p)))).collect()
}

pub fn uninstall_for_user(value: &str, file: &Path) -> Result<(), String> {
    let w = lbf_win::wide::wide_path(file);
    // SAFETY: valid path.
    unsafe {
        let _: BOOL = RemoveFontResourceW(PCWSTR(w.as_ptr()));
    }
    if let Ok(k) = RegKey::create(HKEY_CURRENT_USER, USER_FONTS_KEY) {
        let _ = k.delete_value(value);
    }
    notify_font_change();
    // The file may stay locked by apps that loaded it; the Recycle Bin keeps it recoverable.
    let _ = lbf_win::fileinfo::recycle(None, file);
    Ok(())
}
