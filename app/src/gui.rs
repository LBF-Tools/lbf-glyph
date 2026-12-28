// SPDX-License-Identifier: MIT
//! Glyph window: Characters view (blocks, grid, details) and Fonts view (families, preview, install).

use crate::fonts;
use crate::unicode::{self, Block};
use lbf_core::{AppPaths, settings as cfg};
use lbf_i18n::{Arg, num, tr, tr_args};
use lbf_ui::dialogs::{self, Icon};
use lbf_ui::font::FontKind;
use lbf_ui::layout::Rect;
use lbf_ui::listview::Align;
use lbf_ui::theme::TextColor;
use lbf_ui::tray;
use lbf_ui::window::{self, WindowSpec};
use lbf_ui::{Ctl, EditOpts, Flow, Handler, ListView, NMHDR, Win};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{LVN_ITEMCHANGED, NM_CUSTOMDRAW, NM_DBLCLK};
use windows::Win32::UI::WindowsAndMessaging::*;

const ID_VIEW_CHARS: u16 = 100;
const ID_VIEW_FONTS: u16 = 101;
const ID_SEARCH: u16 = 102;
const ID_BLOCKS: u16 = 103;
const ID_SCROLL: u16 = 104;
const ID_NAME: u16 = 105;
const ID_INFO: u16 = 106;
const ID_COPY: u16 = 107;
const ID_COPY_AS: u16 = 108;
const ID_WHICH_FONTS: u16 = 109;
const ID_FONTS: u16 = 110;
const ID_SAMPLE: u16 = 111;
const ID_SIZE: u16 = 112;
const ID_USE_FONT: u16 = 113;
const ID_INSTALL: u16 = 114;
const ID_UNINSTALL: u16 = 115;
const ID_STATUS: u16 = 116;
const MSG_NAMES: u32 = lbf_ui::WM_TOOL + 1;
const MSG_INIT: u32 = lbf_ui::WM_TOOL + 2;
const MAX_RESULTS: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    face: String,
    sample: String,
    size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { face: "Segoe UI".into(), sample: String::new(), size: 28 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Chars,
    Fonts,
}

struct Ui {
    view_chars: Ctl,
    view_fonts: Ctl,
    search: Ctl,
    blocks: ListView,
    scroll: Ctl,
    name: Ctl,
    info: Ctl,
    copy: Ctl,
    copy_as: Ctl,
    which: Ctl,
    fonts: ListView,
    sample: Ctl,
    size: Ctl,
    use_font: Ctl,
    install: Ctl,
    uninstall: Ctl,
    status: Ctl,
}

struct App {
    paths: AppPaths,
    settings: Settings,
    view: View,
    ui: Option<Ui>,
    blocks: Vec<Block>,
    cps: Vec<u32>,
    top_row: usize,
    sel: Option<u32>,
    grid: Rect,
    detail: Rect,
    preview: Rect,
    families: Vec<String>,
    shown_fonts: Vec<usize>,
    font_filter_cp: Option<u32>,
    names: Option<Arc<Vec<(u32, String)>>>,
    names_loading: bool,
    initial: Option<String>,
}

pub fn run(paths: AppPaths, fonts_view: bool, initial: Option<String>) {
    let settings: Settings = cfg::load(&paths.settings_file());
    let app = App {
        paths,
        settings,
        view: if fonts_view { View::Fonts } else { View::Chars },
        ui: None,
        blocks: vec![],
        cps: vec![],
        top_row: 0,
        sel: None,
        grid: Rect::default(),
        detail: Rect::default(),
        preview: Rect::default(),
        families: vec![],
        shown_fonts: vec![],
        font_filter_cp: None,
        names: None,
        names_loading: false,
        initial,
    };
    let spec = WindowSpec {
        class: "LBF.Glyph.Main".into(),
        title: tr("app-title"),
        width: 1000,
        height: 680,
        min_width: 700,
        min_height: 460,
        accept_files: true,
        main: true,
        popup: false,
    };
    if let Ok(w) = window::create(spec, Box::new(app)) {
        window::show(w);
        lbf_ui::run();
    }
}

const SAMPLES: &[&str] = &[
    "The quick brown fox jumps over the lazy dog 0123456789",
    "زبان فارسی؛ خوش‌نویسی و ۰۱۲۳۴۵۶۷۸۹",
    "العربية: نصٌّ للتجربة",
    "Съешь же ещё этих мягких французских булок",
    "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία",
    "日本語のテキスト · 中文示例 · 한국어 샘플",
    "हिन्दी पाठ का नमूना",
    "!@#$%&*()[]{}<>/\\|~ “quotes” — – …",
];

impl App {
    fn ui(&self) -> &Ui {
        self.ui.as_ref().expect("created")
    }

    fn save(&self) {
        let _ = cfg::save(&self.paths.settings_file(), &self.settings);
    }

    fn cell(&self, w: Win) -> i32 {
        w.s(46)
    }

    fn cols(&self, w: Win) -> usize {
        (self.grid.w / self.cell(w)).max(1) as usize
    }

    fn visible_rows(&self, w: Win) -> usize {
        (self.grid.h / self.cell(w)).max(1) as usize
    }

    fn show_block(&mut self, w: Win, i: usize) {
        let Some(b) = self.blocks.get(i) else { return };
        self.cps = (b.start..=b.end).filter(|c| unicode::is_displayable(*c)).collect();
        self.top_row = 0;
        self.sel = self.cps.first().copied();
        self.update_scroll(w);
        self.update_details();
        w.invalidate();
    }

    fn jump_to(&mut self, w: Win, cp: u32) {
        if let Some(i) = self.blocks.iter().position(|b| (b.start..=b.end).contains(&cp)) {
            self.ui().blocks.select_only(i as i32);
            self.show_block(w, i);
            self.sel = Some(cp);
            if let Some(pos) = self.cps.iter().position(|c| *c == cp) {
                self.top_row = pos / self.cols(w);
            }
            self.update_scroll(w);
            self.update_details();
            w.invalidate();
        }
    }

    fn update_scroll(&self, w: Win) {
        let Some(ui) = &self.ui else { return };
        let rows = self.cps.len().div_ceil(self.cols(w));
        let si = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: rows.saturating_sub(1) as i32,
            nPage: self.visible_rows(w) as u32,
            nPos: self.top_row as i32,
            ..Default::default()
        };
        // SAFETY: our scrollbar control.
        unsafe {
            windows::Win32::UI::Controls::SetScrollInfo(ui.scroll.0, SB_CTL, &si, true);
        }
    }

    fn scroll_to(&mut self, w: Win, row: isize) {
        let rows = self.cps.len().div_ceil(self.cols(w));
        let max = rows.saturating_sub(self.visible_rows(w));
        self.top_row = row.clamp(0, max as isize) as usize;
        self.update_scroll(w);
        w.invalidate();
    }

    fn update_details(&self) {
        let Some(ui) = &self.ui else { return };
        match self.sel {
            Some(cp) => {
                let name = unicode::name(cp);
                ui.name.set_text(if name.is_empty() { "—" } else { &name });
                ui.info.set_text(&lbf_i18n::ltr(&format!("U+{cp:04X}  ·  {}  ·  {}  ·  &#x{cp:X};", unicode::block_name(cp), unicode::category(cp))));
            }
            None => {
                ui.name.set_text("");
                ui.info.set_text("");
            }
        }
    }

    fn search(&mut self, w: Win) {
        let q = self.ui().search.text();
        let q = q.trim().to_string();
        if self.view == View::Fonts {
            self.fill_fonts();
            return;
        }
        if q.is_empty() {
            let i = self.ui().blocks.selected().first().copied().unwrap_or(0) as usize;
            self.show_block(w, i);
            return;
        }
        if let Some(cp) = unicode::parse_code(&q) {
            self.jump_to(w, cp);
            return;
        }
        let Some(names) = self.names.clone() else {
            if !self.names_loading {
                self.names_loading = true;
                let h = w.handle();
                std::thread::spawn(move || {
                    h.post(MSG_NAMES, unicode::all_names());
                });
            }
            self.ui().status.set_text(&tr("loading-names"));
            return;
        };
        let words: Vec<String> = q.to_uppercase().split_whitespace().map(String::from).collect();
        self.cps = names.iter().filter(|(_, n)| words.iter().all(|wd| n.contains(wd.as_str()))).take(MAX_RESULTS).map(|(c, _)| *c).collect();
        self.top_row = 0;
        self.sel = self.cps.first().copied();
        let n = self.cps.len();
        self.ui().status.set_text(&tr_args("found", &[("count", Arg::Str(num(n)))]));
        self.update_scroll(w);
        self.update_details();
        w.invalidate();
    }

    fn fill_fonts(&mut self) {
        let Some(ui) = &self.ui else { return };
        let q = ui.search.text().to_lowercase();
        let allowed: Option<Vec<String>> = self.font_filter_cp.map(|cp| fonts::families_with(cp, &self.families));
        self.shown_fonts = (0..self.families.len())
            .filter(|i| q.is_empty() || self.families[*i].to_lowercase().contains(&q))
            .filter(|i| allowed.as_ref().is_none_or(|a| a.contains(&self.families[*i])))
            .collect();
        ui.fonts.clear();
        for i in &self.shown_fonts {
            ui.fonts.push_row(&[&self.families[*i]]);
        }
        let status = match self.font_filter_cp {
            Some(cp) => {
                tr_args("fonts-with", &[("count", Arg::Str(num(self.shown_fonts.len()))), ("char", Arg::from(format!("{} U+{cp:04X}", unicode::ch(cp))))])
            }
            None => tr_args("fonts-count", &[("count", Arg::Str(num(self.shown_fonts.len())))]),
        };
        ui.status.set_text(&status);
        if let Some(pos) = self.shown_fonts.iter().position(|i| self.families[*i] == self.settings.face) {
            ui.fonts.select_only(pos as i32);
        }
    }

    fn selected_family(&self) -> Option<String> {
        let ui = self.ui.as_ref()?;
        ui.fonts.selected().first().and_then(|r| self.shown_fonts.get(*r as usize)).map(|i| self.families[*i].clone())
    }

    fn apply_view(&mut self, w: Win) {
        let Some(ui) = &self.ui else { return };
        let chars = self.view == View::Chars;
        for c in [ui.blocks.ctl(), ui.scroll, ui.name, ui.info, ui.copy, ui.copy_as, ui.which] {
            c.show(chars);
        }
        for c in [ui.fonts.ctl(), ui.sample, ui.size, ui.use_font, ui.install, ui.uninstall] {
            c.show(!chars);
        }
        ui.view_chars.set_font_kind(w.dpi(), if chars { FontKind::Bold } else { FontKind::Normal });
        ui.view_fonts.set_font_kind(w.dpi(), if chars { FontKind::Normal } else { FontKind::Bold });
        ui.search.set_cue(&tr(if chars { "search-chars" } else { "search-fonts" }));
        if !chars {
            self.fill_fonts();
        } else {
            let n = self.blocks.len();
            ui.status.set_text(&tr_args("blocks-count", &[("count", Arg::Str(num(n)))]));
        }
        let r = w.client_rect();
        self.layout(w, r);
        w.invalidate();
    }

    fn paint(&self, w: Win, dc: HDC) {
        let pal = lbf_ui::theme::palette();
        // SAFETY: GDI drawing; created objects deleted.
        unsafe {
            SetBkMode(dc, TRANSPARENT);
            if self.view == View::Chars {
                let cell = self.cell(w);
                let cols = self.cols(w);
                let g = self.grid;
                let font = fonts::make_font(&self.settings.face, cell * 55 / 100);
                let old = SelectObject(dc, HGDIOBJ(font.0));
                let pen = CreatePen(PS_SOLID, 1, COLORREF(pal.ctl_bg.0 ^ 0x0020_2020));
                let op = SelectObject(dc, HGDIOBJ(pen.0));
                for (k, cp) in self.cps.iter().enumerate().skip(self.top_row * cols).take(self.visible_rows(w) * cols) {
                    let k = k - self.top_row * cols;
                    let (r, c) = ((k / cols) as i32, (k % cols) as i32);
                    let rc = RECT { left: g.x + c * cell, top: g.y + r * cell, right: g.x + (c + 1) * cell, bottom: g.y + (r + 1) * cell };
                    if Some(*cp) == self.sel {
                        let b = CreateSolidBrush(pal.accent);
                        FillRect(dc, &rc, b);
                        let _ = DeleteObject(HGDIOBJ(b.0));
                    }
                    let ob = SelectObject(dc, GetStockObject(NULL_BRUSH));
                    let _ = Rectangle(dc, rc.left, rc.top, rc.right + 1, rc.bottom + 1);
                    SelectObject(dc, ob);
                    SetTextColor(dc, if Some(*cp) == self.sel { COLORREF(0xFFFFFF) } else { pal.fg });
                    let mut t: Vec<u16> = unicode::ch(*cp).encode_utf16().collect();
                    let mut rc2 = rc;
                    DrawTextW(dc, &mut t, &mut rc2, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                }
                SelectObject(dc, op);
                let _ = DeleteObject(HGDIOBJ(pen.0));
                SelectObject(dc, old);
                let _ = DeleteObject(HGDIOBJ(font.0));
                // Big glyph in the details panel.
                if let Some(cp) = self.sel {
                    let d = self.detail;
                    let big = fonts::make_font(&self.settings.face, d.h * 70 / 100);
                    let ob = SelectObject(dc, HGDIOBJ(big.0));
                    let frame = CreateSolidBrush(pal.ctl_bg);
                    FillRect(dc, &RECT { left: d.x, top: d.y, right: d.right(), bottom: d.bottom() }, frame);
                    let _ = DeleteObject(HGDIOBJ(frame.0));
                    SetTextColor(dc, pal.fg);
                    let mut t: Vec<u16> = unicode::ch(cp).encode_utf16().collect();
                    let mut rc = RECT { left: d.x, top: d.y, right: d.right(), bottom: d.bottom() };
                    DrawTextW(dc, &mut t, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    SelectObject(dc, ob);
                    let _ = DeleteObject(HGDIOBJ(big.0));
                }
            } else {
                let Some(face) = self.selected_family() else { return };
                let p = self.preview;
                let size = w.s(self.settings.size as i32);
                let mut y = p.y;
                let custom = self.ui().sample.text();
                let lines: Vec<String> =
                    std::iter::once(face.clone()).chain((!custom.is_empty()).then_some(custom)).chain(SAMPLES.iter().map(|s| s.to_string())).collect();
                for (i, line) in lines.iter().enumerate() {
                    let px = if i == 0 { size * 3 / 2 } else { size };
                    let font = fonts::make_font(&face, px);
                    let old = SelectObject(dc, HGDIOBJ(font.0));
                    SetTextColor(dc, if i == 0 { pal.accent } else { pal.fg });
                    let mut t: Vec<u16> = line.encode_utf16().collect();
                    let mut rc = RECT { left: p.x, top: y, right: p.right(), bottom: p.bottom() };
                    let h = DrawTextW(dc, &mut t, &mut rc, DT_LEFT | DT_TOP | DT_NOPREFIX | DT_WORDBREAK | DT_END_ELLIPSIS);
                    SelectObject(dc, old);
                    let _ = DeleteObject(HGDIOBJ(font.0));
                    y += h + w.s(6);
                    if y > p.bottom() {
                        break;
                    }
                }
            }
        }
    }

    fn cell_at(&self, w: Win, x: i32, y: i32) -> Option<u32> {
        let g = self.grid;
        if x < g.x || y < g.y || x >= g.x + self.cols(w) as i32 * self.cell(w) || y >= g.bottom() {
            return None;
        }
        let (c, r) = (((x - g.x) / self.cell(w)) as usize, ((y - g.y) / self.cell(w)) as usize);
        self.cps.get((self.top_row + r) * self.cols(w) + c).copied()
    }

    fn copy(&self, w: Win, text: &str) {
        lbf_win::clipboard::set_text(Some(w.hwnd), text);
        self.ui().status.set_text(&tr_args("copied", &[("text", Arg::from(lbf_i18n::ltr(text)))]));
    }

    fn init_data(&mut self, w: Win) {
        self.blocks = unicode::blocks();
        for b in &self.blocks {
            self.ui().blocks.push_row(&[&b.name]);
        }
        self.families = fonts::families();
        self.ui().blocks.select_only(0);
        self.show_block(w, 0);
        self.apply_view(w);
        if let Some(q) = self.initial.take() {
            self.ui().search.set_text(&q);
            self.search(w);
        }
    }
}

impl Handler for App {
    fn on_create(&mut self, w: Win) {
        let search = Ctl::edit(w, ID_SEARCH, "", EditOpts::default());
        let blocks = ListView::create(w, ID_BLOCKS);
        blocks.set_columns(&[(String::new(), w.s(220), Align::Start)]);
        blocks.hide_header();
        let fonts_lv = ListView::create(w, ID_FONTS);
        fonts_lv.set_columns(&[(String::new(), w.s(260), Align::Start)]);
        fonts_lv.hide_header();
        let name = Ctl::label(w, ID_NAME, "");
        name.set_font_kind(w.dpi(), FontKind::Bold);
        let info = Ctl::label(w, ID_INFO, "");
        info.set_color(Some(TextColor::Muted));
        let sample = Ctl::edit(w, ID_SAMPLE, &self.settings.sample, EditOpts::default());
        sample.set_cue(&tr("sample-cue"));
        let size = Ctl::slider(w, ID_SIZE, 10, 96);
        size.set_slider(self.settings.size);
        let status = Ctl::label(w, ID_STATUS, "");
        status.set_color(Some(TextColor::Muted));
        // SBS_VERT
        let scroll = Ctl::raw(w, "SCROLLBAR", "", (WS_CHILD | WS_VISIBLE).0 | 0x1, 0, ID_SCROLL);
        self.ui = Some(Ui {
            view_chars: Ctl::button(w, ID_VIEW_CHARS, &tr("view-chars")),
            view_fonts: Ctl::button(w, ID_VIEW_FONTS, &tr("view-fonts")),
            search,
            blocks,
            scroll,
            name,
            info,
            copy: Ctl::button(w, ID_COPY, &tr("copy")),
            copy_as: Ctl::button(w, ID_COPY_AS, &tr("copy-as")),
            which: Ctl::button(w, ID_WHICH_FONTS, &tr("which-fonts")),
            fonts: fonts_lv,
            sample,
            size,
            use_font: Ctl::button(w, ID_USE_FONT, &tr("use-font")),
            install: Ctl::button(w, ID_INSTALL, &tr("install")),
            uninstall: Ctl::button(w, ID_UNINSTALL, &tr("uninstall")),
            status,
        });
        // Block table and font list right after the window appears (keeps start-up fast).
        w.handle().signal(MSG_INIT, 0);
    }

    fn layout(&mut self, w: Win, client: Rect) {
        let Some(ui) = &self.ui else { return };
        let mut f = Flow::new(client, w.dpi(), 12, 8);
        let lh = f.line_h();
        f.place_auto(&ui.view_chars);
        f.place_auto(&ui.view_fonts);
        let rest = f.remaining();
        f.place_edit(&ui.search, rest);
        f.newline();
        let body_h = client.h - f.y - lh - f.gap - f.s(12);
        let left_w = f.s(240);
        if self.view == View::Chars {
            let detail_h = f.s(120);
            f.place(&ui.blocks.ctl(), left_w, body_h);
            let gx = f.x;
            let gw = client.w - gx - f.s(12) - f.s(18);
            let gh = body_h - detail_h - f.gap;
            // Grid is mirrored in RTL by the window layout; it paints in client coordinates.
            self.grid = Rect::new(gx, f.y, gw, gh);
            ui.scroll.set_rect(Rect::new(gx + gw, f.y, f.s(18), gh));
            let dy = f.y + gh + f.gap;
            self.detail = Rect::new(gx, dy, detail_h, detail_h);
            let tx = gx + detail_h + f.s(12);
            let tw = client.w - tx - f.s(12);
            ui.name.set_rect(Rect::new(tx, dy + f.s(6), tw, lh));
            ui.info.set_rect(Rect::new(tx, dy + f.s(6) + lh, tw, lh));
            let mut bx = tx;
            for b in [&ui.copy, &ui.copy_as, &ui.which] {
                let bw = b.preferred_width() + f.s(24);
                b.set_rect(Rect::new(bx, dy + detail_h - lh - f.s(4), bw, lh));
                bx += bw + f.gap;
            }
            self.preview = Rect::default();
        } else {
            f.place(&ui.fonts.ctl(), left_w + f.s(40), body_h);
            let px = f.x;
            let pw = client.w - px - f.s(12);
            ui.sample.set_rect(Rect::new(px, f.y, pw, lh + f.s(4)));
            let row = f.y + lh + f.s(4) + f.gap;
            ui.size.set_rect(Rect::new(px, row, f.s(160), lh));
            let mut bx = px + f.s(170);
            for b in [&ui.use_font, &ui.install, &ui.uninstall] {
                let bw = b.preferred_width() + f.s(24);
                b.set_rect(Rect::new(bx, row, bw, lh));
                bx += bw + f.gap;
            }
            let py = row + lh + f.gap * 2;
            self.preview = Rect::new(px, py, pw, f.y + body_h - py);
            self.grid = Rect::default();
        }
        f.newline();
        f.place_fill(&ui.status, lh);
        self.update_scroll(w);
    }

    fn on_command(&mut self, w: Win, id: u16, code: u16) {
        match id {
            ID_VIEW_CHARS | ID_VIEW_FONTS => {
                self.view = if id == ID_VIEW_CHARS { View::Chars } else { View::Fonts };
                self.ui().search.set_text("");
                self.apply_view(w);
            }
            ID_SEARCH if code == EN_CHANGE as u16 => self.search(w),
            ID_SAMPLE if code == EN_CHANGE as u16 => {
                self.settings.sample = self.ui().sample.text();
                self.save();
                w.invalidate();
            }
            ID_COPY => {
                if let Some(cp) = self.sel {
                    self.copy(w, &unicode::ch(cp));
                }
            }
            ID_COPY_AS => {
                let Some(cp) = self.sel else { return };
                let f = unicode::formats(cp);
                let items: Vec<Option<(u16, String)>> = f.iter().enumerate().map(|(i, (k, v))| Some((900 + i as u16, format!("{k}\t{v}")))).collect();
                let refs: Vec<tray::MenuItem> = items.iter().map(|i| i.as_ref().map(|(id, s)| (*id, s.as_str()))).collect();
                if let Some(c) = tray::popup_menu(w.hwnd, &refs) {
                    let text = f[(c - 900) as usize].1.clone();
                    self.copy(w, &text);
                }
            }
            ID_WHICH_FONTS => {
                self.font_filter_cp = self.sel;
                self.view = View::Fonts;
                self.ui().search.set_text("");
                self.apply_view(w);
            }
            ID_USE_FONT => {
                if let Some(f) = self.selected_family() {
                    self.settings.face = f;
                    self.save();
                    self.ui().status.set_text(&tr_args("using-font", &[("font", Arg::from(self.settings.face.clone()))]));
                }
            }
            ID_INSTALL => {
                let files = dialogs::open_files(Some(w.hwnd), &tr("install"), &[("Fonts", "*.ttf;*.otf;*.ttc")], true);
                let mut done = Vec::new();
                for f in files {
                    match fonts::install_for_user(&f) {
                        Ok(n) => done.push(n),
                        Err(e) => dialogs::message(Some(w.hwnd), &format!("{}\n{e}", f.display()), &tr("app-title"), Icon::Warning),
                    }
                }
                if !done.is_empty() {
                    self.families = fonts::families();
                    self.fill_fonts();
                    self.ui().status.set_text(&tr_args("installed", &[("fonts", Arg::from(done.join(", ")))]));
                }
            }
            ID_UNINSTALL => {
                let user = fonts::user_fonts();
                if user.is_empty() {
                    dialogs::message(Some(w.hwnd), &tr("no-user-fonts"), &tr("app-title"), Icon::Info);
                    return;
                }
                let items: Vec<Option<(u16, String)>> = user.iter().enumerate().map(|(i, (n, _))| Some((900 + i as u16, n.clone()))).collect();
                let refs: Vec<tray::MenuItem> = items.iter().map(|i| i.as_ref().map(|(id, s)| (*id, s.as_str()))).collect();
                if let Some(c) = tray::popup_menu(w.hwnd, &refs) {
                    let (n, p) = &user[(c - 900) as usize];
                    if dialogs::ask_yes_no(Some(w.hwnd), &tr_args("confirm-uninstall", &[("font", Arg::from(n.clone()))]), &tr("app-title")) {
                        let _ = fonts::uninstall_for_user(n, p);
                        self.families = fonts::families();
                        self.fill_fonts();
                    }
                }
            }
            _ => {}
        }
    }

    fn on_slider(&mut self, w: Win, id: u16, pos: u32) {
        if id == ID_SIZE {
            self.settings.size = pos;
            self.save();
            w.invalidate();
        }
    }

    fn on_notify(&mut self, w: Win, nm: &NMHDR, lparam: LPARAM) -> Option<LRESULT> {
        let ui = self.ui.as_ref()?;
        match (nm.idFrom as u16, nm.code) {
            (ID_BLOCKS, NM_CUSTOMDRAW) => Some(ui.blocks.custom_draw(lparam, None)),
            (ID_FONTS, NM_CUSTOMDRAW) => Some(ui.fonts.custom_draw(lparam, None)),
            (ID_BLOCKS, LVN_ITEMCHANGED) => {
                if let Some(i) = ui.blocks.selected().first().map(|i| *i as usize)
                    && ui.search.text().trim().is_empty()
                {
                    self.show_block(w, i);
                }
                None
            }
            (ID_FONTS, LVN_ITEMCHANGED) => {
                w.invalidate();
                None
            }
            (ID_FONTS, NM_DBLCLK) => {
                self.on_command(w, ID_USE_FONT, 0);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn on_message(&mut self, w: Win, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let xy = || ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: standard paint cycle.
                unsafe {
                    let dc = BeginPaint(w.hwnd, &mut ps);
                    self.paint(w, dc);
                    let _ = EndPaint(w.hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if self.view == View::Chars => {
                let (x, y) = xy();
                if let Some(cp) = self.cell_at(w, x, y) {
                    self.sel = Some(cp);
                    self.update_details();
                    w.invalidate();
                    if msg == WM_LBUTTONDBLCLK {
                        self.copy(w, &unicode::ch(cp));
                    }
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL if self.view == View::Chars => {
                let d = ((wparam.0 >> 16) & 0xFFFF) as i16;
                self.scroll_to(w, self.top_row as isize + if d > 0 { -3 } else { 3 });
                Some(LRESULT(0))
            }
            WM_VSCROLL => {
                let page = self.visible_rows(w) as isize;
                let cur = self.top_row as isize;
                let target = match (wparam.0 & 0xFFFF) as i32 {
                    0 => cur - 1,
                    1 => cur + 1,
                    2 => cur - page,
                    3 => cur + page,
                    4 | 5 => ((wparam.0 >> 16) & 0xFFFF) as isize,
                    6 => 0,
                    7 => isize::MAX / 2,
                    _ => cur,
                };
                self.scroll_to(w, target);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn on_app(&mut self, w: Win, msg: u32, _wparam: WPARAM, lparam: LPARAM) {
        if msg == MSG_INIT {
            self.init_data(w);
            let r = w.client_rect();
            self.layout(w, r);
            w.invalidate();
        }
        if msg == MSG_NAMES {
            // SAFETY: MSG_NAMES is only posted with Vec<(u32, String)>.
            self.names = Some(Arc::new(unsafe { lbf_ui::post::take::<Vec<(u32, String)>>(lparam) }));
            self.search(w);
        }
    }

    fn on_drop_files(&mut self, w: Win, files: Vec<std::path::PathBuf>) {
        let fonts_only: Vec<_> =
            files.into_iter().filter(|f| f.extension().is_some_and(|e| ["ttf", "otf", "ttc"].contains(&e.to_string_lossy().to_lowercase().as_str()))).collect();
        if !fonts_only.is_empty()
            && dialogs::ask_yes_no(Some(w.hwnd), &tr_args("confirm-install", &[("count", Arg::Str(num(fonts_only.len())))]), &tr("app-title"))
        {
            for f in &fonts_only {
                let _ = fonts::install_for_user(f);
            }
            self.families = fonts::families();
            self.fill_fonts();
        }
    }
}
