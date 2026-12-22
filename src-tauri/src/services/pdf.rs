//! Minimal pure write-only PDF generator backed by `pdf-writer`.
//!
//! Avoids any PDF parser / `lopdf` dependency while preserving exact A4
//! millimeter geometry, built-in `Helvetica` / `Helvetica-Bold` (`WinAnsiEncoding`)
//! typography, and deterministic multi-page output matching AquaSync.

mod indic;
use unicode_segmentation::UnicodeSegmentation;
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

const MM_TO_PT: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfFont {
    Regular,
    Bold,
}

impl PdfFont {
    fn resource_name(self) -> Name<'static> {
        match self {
            PdfFont::Regular => Name(b"F1"),
            PdfFont::Bold => Name(b"F2"),
        }
    }
}

// Base-14 Helvetica glyph advances in 1/1000 em, in WinAnsi order from byte 32.
const HELVETICA_WIDTHS: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    350, 556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, 350,
    222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667, 278, 333, 556,
    556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333, 400, 584, 333, 333, 333, 556,
    537, 278, 333, 333, 365, 556, 834, 834, 834, 611, 667, 667, 667, 667, 667, 667, 1000, 722, 667,
    667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722,
    722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278,
    278, 556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];

const BOLD_WIDTHS: [u16; 224] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
    350, 556, 350, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, 350,
    278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 350, 500, 667, 278, 333, 556,
    556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333, 400, 584, 333, 333, 333, 611,
    556, 278, 333, 333, 365, 556, 834, 834, 834, 611, 722, 722, 722, 722, 722, 722, 1000, 722, 667,
    667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722,
    722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278,
    278, 611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
];

pub(crate) fn text_width(font: PdfFont, size: f32, text: &str) -> f32 {
    if needs_shaping(text) { return indic::layout(None,size,text,0.0,0.0); }
    let safe = sanitize_pdf_text(text);
    let widths = match font {
        PdfFont::Regular => &HELVETICA_WIDTHS,
        PdfFont::Bold => &BOLD_WIDTHS,
    };
    safe.chars()
        .map(|ch| {
            let idx = (ch as usize).saturating_sub(32).min(widths.len() - 1);
            u32::from(widths[idx])
        })
        .sum::<u32>() as f32
        * size
        / (1000.0 * MM_TO_PT)
}

pub(crate) fn wrap_text(font: PdfFont, size: f32, width: f32, text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut used = 0.0;
        let space = text_width(font, size, " ");
        for word in paragraph.split_whitespace() {
            let word_width = text_width(font, size, word);
            if !line.is_empty() && used + space + word_width > width {
                lines.push(std::mem::take(&mut line));
                used = 0.0;
            }
            if !line.is_empty() {
                line.push(' ');
                used += space;
            }
            if word_width <= width {
                line.push_str(word);
                used += word_width;
                continue;
            }
            for ch in word.graphemes(true) {
                let advance = text_width(font, size, ch);
                if !line.is_empty() && used + advance > width {
                    lines.push(std::mem::take(&mut line));
                    used = 0.0;
                }
                line.push_str(ch);
                used += advance;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

fn needs_shaping(text: &str) -> bool {
    !text.is_ascii() && text.chars().any(|c| c as u32 > 255)
}

pub struct PdfLayer {
    used: indic::Inventory,
    content: Content,
}

impl PdfLayer {
    pub fn new() -> Self {
        Self {
            used: Default::default(),
            content: Content::new(),
        }
    }

    pub fn write_text(&mut self, font: PdfFont, size: f32, x_mm: f32, y_mm: f32, text: &str) {
        if needs_shaping(text) {

            indic::layout(Some(self), size,text,x_mm,y_mm);

            return;
        }
        let safe = sanitize_pdf_text(text);
        let bytes: Vec<u8> = safe.chars().map(|ch| ch as u8).collect();
        self.content
            .begin_text()
            .set_font(font.resource_name(), size)
            .next_line(x_mm * MM_TO_PT, y_mm * MM_TO_PT)
            .show(Str(&bytes))
            .end_text();
    }

    pub fn draw_line(&mut self, x1_mm: f32, y1_mm: f32, x2_mm: f32, y2_mm: f32) {
        self.draw_line_styled(x1_mm, y1_mm, x2_mm, y2_mm, 0.74, 0.45);
    }

    pub(crate) fn draw_line_styled(
        &mut self,
        x1_mm: f32,
        y1_mm: f32,
        x2_mm: f32,
        y2_mm: f32,
        gray: f32,
        width_pt: f32,
    ) {
        self.content
            .save_state()
            .set_stroke_gray(gray)
            .set_line_width(width_pt)
            .move_to(x1_mm * MM_TO_PT, y1_mm * MM_TO_PT)
            .line_to(x2_mm * MM_TO_PT, y2_mm * MM_TO_PT)
            .stroke()
            .restore_state();
    }

    pub(crate) fn fill_gray(&mut self, x: f32, y: f32, width: f32, height: f32, gray: f32) {
        self.content
            .save_state()
            .set_fill_gray(gray)
            .rect(
                x * MM_TO_PT,
                y * MM_TO_PT,
                width * MM_TO_PT,
                height * MM_TO_PT,
            )
            .fill_nonzero()
            .restore_state();
    }

    #[allow(dead_code)]
    pub(crate) fn outline_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.outline_rect_styled(x, y, width, height, 0.74, 0.45);
    }

    pub(crate) fn outline_rect_styled(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        gray: f32,
        width_pt: f32,
    ) {
        self.content
            .save_state()
            .set_stroke_gray(gray)
            .set_line_width(width_pt)
            .rect(
                x * MM_TO_PT,
                y * MM_TO_PT,
                width * MM_TO_PT,
                height * MM_TO_PT,
            )
            .stroke()
            .restore_state();
    }

    pub(crate) fn write_center(
        &mut self,
        font: PdfFont,
        size: f32,
        center_x_mm: f32,
        y_mm: f32,
        text: &str,
    ) {
        let w = text_width(font, size, text);
        self.write_text(font, size, center_x_mm - w / 2.0, y_mm, text);
    }

    pub(crate) fn write_text_gray(
        &mut self,
        font: PdfFont,
        size: f32,
        x_mm: f32,
        y_mm: f32,
        gray: f32,
        text: &str,
    ) {
        if needs_shaping(text) {
            self.content.save_state().set_fill_gray(gray);
            indic::layout(Some(self), size,text,x_mm,y_mm);
            self.content.restore_state();
            return;
        }
        let safe = sanitize_pdf_text(text);
        let bytes: Vec<u8> = safe.chars().map(|ch| ch as u8).collect();
        self.content
            .save_state()
            .set_fill_gray(gray)
            .begin_text()
            .set_font(font.resource_name(), size)
            .next_line(x_mm * MM_TO_PT, y_mm * MM_TO_PT)
            .show(Str(&bytes))
            .end_text()
            .restore_state();
    }

    pub(crate) fn write_right(&mut self, font: PdfFont, size: f32, right: f32, y: f32, text: &str) {
        self.write_text(font, size, right - text_width(font, size, text), y, text);
    }

    pub(crate) fn write_text_rgb(
        &mut self,
        font: PdfFont,
        size: f32,
        x_mm: f32,
        y_mm: f32,
        rgb: [f32; 3],
        text: &str,
    ) {
        if needs_shaping(text) {
            self.content.save_state().set_fill_rgb(rgb[0], rgb[1], rgb[2]);
            indic::layout(Some(self), size,text,x_mm,y_mm);
            self.content.restore_state();
            return;
        }
        let safe = sanitize_pdf_text(text);
        let bytes: Vec<u8> = safe.chars().map(|ch| ch as u8).collect();
        self.content
            .save_state()
            .set_fill_rgb(rgb[0], rgb[1], rgb[2])
            .begin_text()
            .set_font(font.resource_name(), size)
            .next_line(x_mm * MM_TO_PT, y_mm * MM_TO_PT)
            .show(Str(&bytes))
            .end_text()
            .restore_state();
    }

    pub(crate) fn write_right_rgb(
        &mut self,
        font: PdfFont,
        size: f32,
        right_mm: f32,
        y_mm: f32,
        rgb: [f32; 3],
        text: &str,
    ) {
        self.write_text_rgb(font, size, right_mm - text_width(font, size, text), y_mm, rgb, text);
    }

    pub(crate) fn draw_line_rgb(
        &mut self,
        x1_mm: f32,
        y1_mm: f32,
        x2_mm: f32,
        y2_mm: f32,
        line_width_pt: f32,
        rgb: [f32; 3],
    ) {
        self.content
            .save_state()
            .set_stroke_rgb(rgb[0], rgb[1], rgb[2])
            .set_line_width(line_width_pt)
            .move_to(x1_mm * MM_TO_PT, y1_mm * MM_TO_PT)
            .line_to(x2_mm * MM_TO_PT, y2_mm * MM_TO_PT)
            .stroke()
            .restore_state();
    }

    pub(crate) fn fill_rect_rgb(
        &mut self,
        x_mm: f32,
        y_mm: f32,
        w_mm: f32,
        h_mm: f32,
        rgb: [f32; 3],
    ) {
        self.content
            .save_state()
            .set_fill_rgb(rgb[0], rgb[1], rgb[2])
            .rect(
                x_mm * MM_TO_PT,
                y_mm * MM_TO_PT,
                w_mm * MM_TO_PT,
                h_mm * MM_TO_PT,
            )
            .fill_nonzero()
            .restore_state();
    }

    fn path_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r_top: f32, r_bot: f32) {
        const K: f32 = 0.552_284_8;
        let x0 = x * MM_TO_PT;
        let y0 = y * MM_TO_PT;
        let x1 = (x + w) * MM_TO_PT;
        let y1 = (y + h) * MM_TO_PT;
        let rt = r_top.min(w * 0.5).min(h * 0.5) * MM_TO_PT;
        let rb = r_bot.min(w * 0.5).min(h * 0.5) * MM_TO_PT;

        self.content.move_to(x0 + rb, y0);
        self.content.line_to(x1 - rb, y0);
        if rb > 0.0 {
            self.content.cubic_to(x1 - rb * (1.0 - K), y0, x1, y0 + rb * (1.0 - K), x1, y0 + rb);
        }
        self.content.line_to(x1, y1 - rt);
        if rt > 0.0 {
            self.content.cubic_to(x1, y1 - rt * (1.0 - K), x1 - rt * (1.0 - K), y1, x1 - rt, y1);
        }
        self.content.line_to(x0 + rt, y1);
        if rt > 0.0 {
            self.content.cubic_to(x0 + rt * (1.0 - K), y1, x0, y1 - rt * (1.0 - K), x0, y1 - rt);
        }
        self.content.line_to(x0, y0 + rb);
        if rb > 0.0 {
            self.content.cubic_to(x0, y0 + rb * (1.0 - K), x0 + rb * (1.0 - K), y0, x0 + rb, y0);
        }
        self.content.close_path();
    }

    pub(crate) fn fill_round_rect_rgb(
        &mut self,
        x_mm: f32,
        y_mm: f32,
        w_mm: f32,
        h_mm: f32,
        r_mm: f32,
        rgb: [f32; 3],
    ) {
        self.content.save_state().set_fill_rgb(rgb[0], rgb[1], rgb[2]);
        self.path_round_rect(x_mm, y_mm, w_mm, h_mm, r_mm, r_mm);
        self.content.fill_nonzero().restore_state();
    }

    pub(crate) fn fill_top_round_rect_rgb(
        &mut self,
        x_mm: f32,
        y_mm: f32,
        w_mm: f32,
        h_mm: f32,
        r_mm: f32,
        rgb: [f32; 3],
    ) {
        self.content.save_state().set_fill_rgb(rgb[0], rgb[1], rgb[2]);
        self.path_round_rect(x_mm, y_mm, w_mm, h_mm, r_mm, 0.0);
        self.content.fill_nonzero().restore_state();
    }

    pub(crate) fn stroke_round_rect_rgb(
        &mut self,
        x_mm: f32,
        y_mm: f32,
        w_mm: f32,
        h_mm: f32,
        r_mm: f32,
        line_width_pt: f32,
        rgb: [f32; 3],
    ) {
        self.content
            .save_state()
            .set_stroke_rgb(rgb[0], rgb[1], rgb[2])
            .set_line_width(line_width_pt);
        self.path_round_rect(x_mm, y_mm, w_mm, h_mm, r_mm, r_mm);
        self.content.stroke().restore_state();
    }

    pub(crate) fn fill_circle_rgb(&mut self, cx_mm: f32, cy_mm: f32, r_mm: f32, rgb: [f32; 3]) {
        self.fill_round_rect_rgb(cx_mm - r_mm, cy_mm - r_mm, r_mm * 2.0, r_mm * 2.0, r_mm, rgb);
    }

    pub(crate) fn stroke_circle_rgb(
        &mut self,
        cx_mm: f32,
        cy_mm: f32,
        r_mm: f32,
        line_width_pt: f32,
        rgb: [f32; 3],
    ) {
        self.stroke_round_rect_rgb(
            cx_mm - r_mm,
            cy_mm - r_mm,
            r_mm * 2.0,
            r_mm * 2.0,
            r_mm,
            line_width_pt,
            rgb,
        );
    }

    pub(crate) fn fill_polygon_rgb(&mut self, pts_mm: &[(f32, f32)], rgb: [f32; 3]) {
        if pts_mm.is_empty() {
            return;
        }
        self.content.save_state().set_fill_rgb(rgb[0], rgb[1], rgb[2]);
        self.content.move_to(pts_mm[0].0 * MM_TO_PT, pts_mm[0].1 * MM_TO_PT);
        for &(x, y) in &pts_mm[1..] {
            self.content.line_to(x * MM_TO_PT, y * MM_TO_PT);
        }
        self.content.close_path().fill_nonzero().restore_state();
    }
}

pub struct PdfDoc {
    title: String,
    pages: Vec<Vec<u8>>,
    width: f32,
    height: f32,
}

impl PdfDoc {
    pub fn new(title: impl Into<String>) -> Self {
        Self::a4(title, false)
    }

    pub(crate) fn a4(title: impl Into<String>, landscape: bool) -> Self {
        let (width, height) = if landscape {
            (297.0, 210.0)
        } else {
            (210.0, 297.0)
        };
        Self {
            title: title.into(),
            pages: Vec::new(),
            width,
            height,
        }
    }

    pub fn finish_page_and_next(&mut self, layer: PdfLayer) -> PdfLayer {
        self.pages.push(layer.content.finish().to_vec());
        PdfLayer { used:layer.used, content:Content::new() }
    }

    pub fn finish(mut self, last_layer: PdfLayer) -> Vec<u8> {
        let used = self.finish_page_and_next(last_layer).used;

        let mut alloc = Ref::new(1);
        let catalog_id = alloc.bump();
        let page_tree_id = alloc.bump();
        let info_id = alloc.bump();
        let font_reg_id = alloc.bump();
        let font_bold_id = alloc.bump();

        let mut pdf = Pdf::new();
        pdf.catalog(catalog_id).pages(page_tree_id);
        pdf.document_info(info_id)
            .title(TextStr(&self.title))
            .creator(TextStr("Hisab Desktop"));

        pdf.type1_font(font_reg_id)
            .base_font(Name(b"Helvetica"))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
        pdf.type1_font(font_bold_id)
            .base_font(Name(b"Helvetica-Bold"))
            .encoding_predefined(Name(b"WinAnsiEncoding"));

        let embedded = indic::embed(&mut pdf, &mut alloc, used);
        let mut page_ids = Vec::with_capacity(self.pages.len());
        for stream_bytes in &self.pages {
            let page_id = alloc.bump();
            let content_id = alloc.bump();
            page_ids.push(page_id);

            let mut page = pdf.page(page_id);
            page.parent(page_tree_id);
            page.media_box(Rect::new(
                0.0,
                0.0,
                self.width * MM_TO_PT,
                self.height * MM_TO_PT,
            ));
            page.contents(content_id);
            page.resources()
                .fonts()
                .pairs([(Name(b"F1"), font_reg_id), (Name(b"F2"), font_bold_id)].into_iter().chain(embedded.iter().copied()));
            page.finish();

            pdf.stream(content_id, stream_bytes);
        }

        pdf.pages(page_tree_id)
            .kids(page_ids.iter().copied())
            .count(page_ids.len() as i32);

        pdf.finish()
    }
}

pub fn sanitize_pdf_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '₹' => out.push_str("Rs. "),
            '–' | '—' | '−' => out.push('-'),
            '‘' | '’' => out.push('\''),
            '“' | '”' => out.push('"'),
            '•' | '·' => out.push('*'),
            '…' => out.push_str("..."),
            '\r' | '\n' | '\t' => out.push(' '),
            c if c.is_ascii() && !c.is_control() => out.push(c),
            // Printable WinAnsi / Latin-1 supplement characters (0xA0..=0xFF)
            c if ('\u{00A0}'..='\u{00FF}').contains(&c) => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_multipage_winansi_pdf_with_escaping() {
        let mut doc = PdfDoc::new("Invoice (Test) — ₹100");
        let mut layer = PdfLayer::new();
        layer.write_text(PdfFont::Bold, 14.0, 14.0, 280.0, "Hisab (East)\\West");
        layer.write_text(PdfFont::Regular, 10.0, 14.0, 275.0, "Unbalanced)Paren");
        layer.write_text(
            PdfFont::Regular,
            10.0,
            14.0,
            270.0,
            "Total: ₹1,250.00 ‘OK’ — £10",
        );
        layer.draw_line(12.0, 265.0, 198.0, 265.0);

        layer = doc.finish_page_and_next(layer);
        layer.write_text(PdfFont::Regular, 10.0, 14.0, 280.0, "Page 2 continuation");

        layer.write_text(PdfFont::Regular, 10.0, 14.0, 260.0, "£10");
        let bytes = doc.finish(layer);
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1."));
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(text.contains("/BaseFont /Helvetica"));
        assert!(text.contains("/BaseFont /Helvetica-Bold"));
        assert!(text.contains("/Encoding /WinAnsiEncoding"));
        assert!(text.contains("/Count 2"));
        assert!(text.contains("Hisab (East)\\\\West"));
        assert!(text.contains("Unbalanced\\)Paren"));
        // Non-ASCII WinAnsi string is emitted cleanly as PDF hex literal with byte 0xA3 ('£') + "10"
        assert!(text.contains("A33130>") || text.contains("a33130>"));
    }
}

#[cfg(test)]
#[test]
fn shaped_indic_inventory() {
    let mut layer = PdfLayer::new();
    for (i,t) in ["Hindi हिन्दी ₹236.00", "मराठी", "ગુજરાતી", "తెలుగు", "தமிழ்", "বাংলা", "ಕನ್ನಡ"].iter().enumerate() {
        layer.write_text(PdfFont::Regular,14.,15.,260.-i as f32*12.,t);
        assert!(text_width(PdfFont::Regular,14.,t)>0.);
    }
    assert_eq!(layer.used.len(),7);
    for glyphs in layer.used.values() { assert!(glyphs.glyphs.iter().all(|g|g.0!=0)); }
    let bytes=PdfDoc::new("Test").finish(layer);
    assert!(String::from_utf8_lossy(&bytes).contains("/ActualText"));
}
