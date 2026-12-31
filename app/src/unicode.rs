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

/// The character reference for HTML. A few have none: browsers read those numbers as another character (`&#x80;` is €).
pub fn html(cp: u32) -> Option<String> {
    (!matches!(cp, 0 | 0x0D | 0x80..=0x9F)).then(|| format!("&#x{cp:X};"))
}

/// Copy formats: (label, text).
pub fn formats(cp: u32) -> Vec<(&'static str, String)> {
    let c = ch(cp);
    let utf16: Vec<u16> = c.encode_utf16().collect();
    let js = if cp > 0xFFFF { format!("\\u{{{cp:X}}}") } else { format!("\\u{cp:04X}") };
    // C does not allow \u below U+00A0; octal always has three digits, so a digit behind it does no harm (unlike \x).
    let cesc = match cp {
        0..0xA0 => c.bytes().map(|b| format!("\\{b:03o}")).collect(),
        0x1_0000.. => format!("\\U{cp:08X}"),
        _ => format!("\\u{cp:04X}"),
    };
    let utf8: Vec<String> = c.bytes().map(|b| format!("{b:02X}")).collect();
    let utf16: Vec<String> = utf16.iter().map(|u| format!("{u:04X}")).collect();
    let mut v = vec![("char", c), ("U+", format!("U+{cp:04X}"))];
    v.extend(html(cp).map(|h| ("HTML", h)));
    v.extend([("JS", js), ("Rust", format!("'\\u{{{cp:x}}}'")), ("C", cesc), ("UTF-8", utf8.join(" ")), ("UTF-16", utf16.join(" "))]);
    v
}

/// What the search box asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Query {
    /// These characters: a code ("U+0628", "0x628", "1F600"), or pasted characters. None if the code is not a character.
    Chars(Vec<u32>),
    /// Words of a name that may also be one character or code: "x", "face".
    Either(u32),
    Name,
}

pub fn parse_query(raw: &str) -> Query {
    let q = raw.trim();
    // A pasted space of some kind, or characters no name contains (an emoji is often several).
    if q.is_empty() || !q.is_ascii() {
        let mut v: Vec<u32> = Vec::new();
        for c in if q.is_empty() { raw } else { q }.chars() {
            if !v.contains(&(c as u32)) {
                v.push(c as u32);
            }
        }
        return Query::Chars(v);
    }
    let hex = |s: &str| {
        let ok = (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit());
        ok.then(|| u32::from_str_radix(s, 16).ok().filter(|c| char::from_u32(*c).is_some()))
    };
    if let Some(h) = ["U+", "u+", "0x", "0X"].iter().find_map(|p| q.strip_prefix(p))
        && let Some(cp) = hex(h)
    {
        return Query::Chars(cp.into_iter().collect());
    }
    if q.len() == 1 {
        return Query::Either(q.as_bytes()[0] as u32);
    }
    match hex(q).flatten() {
        Some(cp) if q.bytes().any(|b| b.is_ascii_digit()) => Query::Chars(vec![cp]),
        Some(cp) if is_assigned(cp) => Query::Either(cp),
        _ => Query::Name,
    }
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
        let b = blocks();
        assert!(b.len() > 250 && b[0].name == "Basic Latin" && b[0].start == 0 && b[0].end == 0x7F);
    }

    #[test]
    fn queries() {
        use Query::*;
        for (q, want) in [
            ("U+06CC", Chars(vec![0x6CC])),
            (" u+6cc ", Chars(vec![0x6CC])),
            ("0x628", Chars(vec![0x628])),
            ("1F600", Chars(vec![0x1F600])),
            ("ی", Chars(vec![0x6CC])),
            ("😀", Chars(vec![0x1F600])),
            // An emoji of two parts, a decomposed letter, invisible characters.
            ("\u{2764}\u{FE0F}", Chars(vec![0x2764, 0xFE0F])),
            ("e\u{301}", Chars(vec![0x65, 0x301])),
            ("\u{A0}", Chars(vec![0xA0])),
            ("\u{200C}", Chars(vec![0x200C])),
            // Not characters: surrogates, too large.
            ("U+D800", Chars(vec![])),
            ("U+DFFF", Chars(vec![])),
            ("U+110000", Chars(vec![])),
            ("U+FFFFFFFF", Chars(vec![])),
            ("U+10FFFF", Chars(vec![0x10FFFF])),
            // Words that look like codes.
            ("face", Either(0xFACE)),
            ("a", Either(0x61)),
            ("5", Either(0x35)),
            ("&", Either(0x26)),
            ("dddd", Name),
            ("hello", Name),
            ("U+", Name),
            ("U+xyz", Name),
            ("U+123456789", Name),
        ] {
            assert_eq!(parse_query(q), want, "{q}");
        }
    }

    #[test]
    fn copy_formats() {
        let get = |cp: u32, k: &str| formats(cp).into_iter().find(|f| f.0 == k).map(|f| f.1);
        let all = |cp: u32| ["U+", "HTML", "JS", "Rust", "C", "UTF-8", "UTF-16"].map(|k| get(cp, k).unwrap());
        assert_eq!(all(0x6CC), ["U+06CC", "&#x6CC;", "\\u06CC", "'\\u{6cc}'", "\\u06CC", "DB 8C", "06CC"]);
        assert_eq!(all(0x1F600), ["U+1F600", "&#x1F600;", "\\u{1F600}", "'\\u{1f600}'", "\\U0001F600", "F0 9F 98 80", "D83D DE00"]);
        assert_eq!(all(0x10FFFF)[4..], ["\\U0010FFFF", "F4 8F BF BF", "DBFF DFFF"]);
        // \u0041 is an error in C.
        assert_eq!(all(0x41), ["U+0041", "&#x41;", "\\u0041", "'\\u{41}'", "\\101", "41", "0041"]);
        assert_eq!(get(0x9F, "C").unwrap(), "\\302\\237");
        assert_eq!(get(0xA0, "C").unwrap(), "\\u00A0");
        assert_eq!([0, 0x0D, 0x80, 0x9F].map(html), [None, None, None, None]);
        assert_eq!(html(0x0A).unwrap(), "&#xA;");
    }
}
