// SPDX-License-Identifier: MIT
//! Unicode data from the ICU library that ships with Windows (icu.dll, Windows 10 1903+):
//! names, blocks and general categories — nothing bundled.

use windows::Win32::Globalization::*;
use windows::core::PSTR;

pub struct Block {
    pub name: String,
    pub start: u32,
    pub end: u32,
}

fn prop_name(prop: UProperty, value: i32, long: bool) -> String {
    // SAFETY: ICU returns a static NUL-terminated string or null.
    unsafe {
        let p = u_getPropertyValueName(prop, value, if long { U_LONG_PROPERTY_NAME } else { U_SHORT_PROPERTY_NAME });
        if p.is_null() { String::new() } else { p.to_string().unwrap_or_default().replace('_', " ") }
    }
}

/// All blocks with at least one assigned character, in code-point order.
pub fn blocks() -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut cur: Option<(i32, u32)> = None;
    for cp in 0..=0x10FFFFu32 {
        // SAFETY: plain ICU lookup.
        let code = unsafe { ublock_getCode(cp as i32) }.0;
        match cur {
            Some((c, _)) if c == code => {}
            _ => {
                if let Some((c, start)) = cur.take()
                    && c != 0
                {
                    out.push(Block { name: prop_name(UCHAR_BLOCK, c, true), start, end: cp - 1 });
                }
                cur = Some((code, cp));
            }
        }
    }
    if let Some((c, start)) = cur
        && c != 0
    {
        out.push(Block { name: prop_name(UCHAR_BLOCK, c, true), start, end: 0x10FFFF });
    }
    out.retain(|b| !b.name.contains("Surrogates") && !b.name.contains("Private Use"));
    out
}

pub fn is_assigned(cp: u32) -> bool {
    // SAFETY: plain ICU lookup; category 0 = unassigned, 18 = surrogate.
    let t = unsafe { u_charType(cp as i32) };
    t != 0 && t != 18
}

/// Assigned and visible in a grid (not a control character).
pub fn is_displayable(cp: u32) -> bool {
    // SAFETY: plain ICU lookup; 15 = control.
    is_assigned(cp) && unsafe { u_charType(cp as i32) } != 15
}

pub fn name(cp: u32) -> String {
    let mut buf = [0u8; 128];
    let mut err = UErrorCode(0);
    // SAFETY: buffer and length match.
    let n = unsafe { u_charName(cp as i32, U_UNICODE_CHAR_NAME, PSTR(buf.as_mut_ptr()), buf.len() as i32, &mut err) };
    if n > 0 { String::from_utf8_lossy(&buf[..n as usize]).into_owned() } else { String::new() }
}

pub fn category(cp: u32) -> String {
    // SAFETY: plain ICU lookup.
    let t = unsafe { u_charType(cp as i32) } as i32;
    prop_name(UCHAR_GENERAL_CATEGORY, t, true)
}

pub fn block_name(cp: u32) -> String {
    // SAFETY: plain ICU lookup.
    let code = unsafe { ublock_getCode(cp as i32) }.0;
    prop_name(UCHAR_BLOCK, code, true)
}

/// Every named character (for name search). ~150k entries; build once on a worker thread.
pub fn all_names() -> Vec<(u32, String)> {
    let mut v = Vec::with_capacity(160_000);
    for cp in 0..=0x10FFFFu32 {
        if is_assigned(cp) {
            let n = name(cp);
            if !n.is_empty() {
                v.push((cp, n));
            }
        }
    }
    v
}

pub fn ch(cp: u32) -> String {
    char::from_u32(cp).map(String::from).unwrap_or_default()
}

/// Copy formats: (label, text).
pub fn formats(cp: u32) -> Vec<(&'static str, String)> {
    let c = ch(cp);
    let utf16: Vec<u16> = c.encode_utf16().collect();
    let js = if cp > 0xFFFF { format!("\\u{{{cp:X}}}") } else { format!("\\u{cp:04X}") };
    let cesc = if cp > 0xFFFF { format!("\\U{cp:08X}") } else { format!("\\u{cp:04X}") };
    let utf8: String = c.bytes().map(|b| format!("{b:02X} ")).collect();
    vec![
        ("char", c.clone()),
        ("U+", format!("U+{cp:04X}")),
        ("HTML", format!("&#x{cp:X};")),
        ("JS", js),
        ("Rust", format!("'\\u{{{cp:x}}}'")),
        ("C", cesc),
        ("UTF-8", utf8.trim().to_string()),
        ("UTF-16", utf16.iter().map(|u| format!("{u:04X}")).collect::<Vec<_>>().join(" ")),
    ]
}

/// Parses "U+0628", "0628", "0x628" or a single character into a code point.
pub fn parse_code(q: &str) -> Option<u32> {
    let q = q.trim();
    let mut chars = q.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && !c.is_ascii_hexdigit()
    {
        return Some(c as u32);
    }
    let hex = q.strip_prefix("U+").or_else(|| q.strip_prefix("u+")).or_else(|| q.strip_prefix("0x")).unwrap_or(q);
    (hex.len() >= 2 && hex.len() <= 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
        .filter(|c| *c <= 0x10FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icu_lookups() {
        assert_eq!(name(0x628), "ARABIC LETTER BEH");
        assert_eq!(name(0x1F600), "GRINNING FACE");
        assert_eq!(block_name(0x41), "Basic Latin");
        assert_eq!(category(0x628), "Other Letter");
        assert_eq!(parse_code("U+06CC"), Some(0x6CC));
        assert_eq!(parse_code("ی"), Some(0x6CC));
        assert!(parse_code("hello").is_none());
        let b = blocks();
        assert!(b.len() > 250 && b[0].name == "Basic Latin" && b[0].start == 0 && b[0].end == 0x7F);
        assert_eq!(formats(0x1F600)[3].1, "\\u{1F600}");
    }
}
