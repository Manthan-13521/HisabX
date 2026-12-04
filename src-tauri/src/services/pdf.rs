//! Minimal pure write-only PDF generator backed by `pdf-writer`.
//!
//! Avoids any PDF parser / `lopdf` dependency while preserving exact A4
//! millimeter geometry, built-in `Helvetica` / `Helvetica-Bold` (`WinAnsiEncoding`)
//! typography, and deterministic multi-page output.

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

const MM_TO_PT: f32 = 72.0 / 25.4;
const A4_WIDTH_PT: f32 = 210.0 * MM_TO_PT;
const A4_HEIGHT_PT: f32 = 297.0 * MM_TO_PT;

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

pub struct PdfLayer {
    content: Content,
}

impl PdfLayer {
    pub fn new() -> Self {
        Self {
            content: Content::new(),
        }
    }

    pub fn write_text(&mut self, font: PdfFont, size: f32, x_mm: f32, y_mm: f32, text: &str) {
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
        self.content
            .save_state()
            .set_stroke_rgb(0.2, 0.2, 0.2)
            .set_line_width(1.0)
            .move_to(x1_mm * MM_TO_PT, y1_mm * MM_TO_PT)
            .line_to(x2_mm * MM_TO_PT, y2_mm * MM_TO_PT)
            .stroke()
            .restore_state();
    }
}

pub struct PdfDoc {
    title: String,
    pages: Vec<Vec<u8>>,
}

impl PdfDoc {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: sanitize_pdf_text(&title.into()),
            pages: Vec::new(),
        }
    }

    pub fn finish_page_and_next(&mut self, layer: PdfLayer) -> PdfLayer {
        self.pages.push(layer.content.finish().to_vec());
        PdfLayer::new()
    }

    pub fn finish(mut self, last_layer: PdfLayer) -> Vec<u8> {
        self.pages.push(last_layer.content.finish().to_vec());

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
            .creator(TextStr("AquaSync Business Desktop"));

        pdf.type1_font(font_reg_id)
            .base_font(Name(b"Helvetica"))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
        pdf.type1_font(font_bold_id)
            .base_font(Name(b"Helvetica-Bold"))
            .encoding_predefined(Name(b"WinAnsiEncoding"));

        let mut page_ids = Vec::with_capacity(self.pages.len());
        for stream_bytes in &self.pages {
            let page_id = alloc.bump();
            let content_id = alloc.bump();
            page_ids.push(page_id);

            let mut page = pdf.page(page_id);
            page.parent(page_tree_id);
            page.media_box(Rect::new(0.0, 0.0, A4_WIDTH_PT, A4_HEIGHT_PT));
            page.contents(content_id);
            page.resources()
                .fonts()
                .pairs([(Name(b"F1"), font_reg_id), (Name(b"F2"), font_bold_id)]);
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
        layer.write_text(PdfFont::Bold, 14.0, 14.0, 280.0, "AquaSync (East)\\West");
        layer.write_text(PdfFont::Regular, 10.0, 14.0, 275.0, "Unbalanced)Paren");
        layer.write_text(PdfFont::Regular, 10.0, 14.0, 270.0, "Total: ₹1,250.00 ‘OK’ — £10");
        layer.draw_line(12.0, 265.0, 198.0, 265.0);

        layer = doc.finish_page_and_next(layer);
        layer.write_text(PdfFont::Regular, 10.0, 14.0, 280.0, "Page 2 continuation");

        let bytes = doc.finish(layer);
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1."));
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(text.contains("/BaseFont /Helvetica"));
        assert!(text.contains("/BaseFont /Helvetica-Bold"));
        assert!(text.contains("/Encoding /WinAnsiEncoding"));
        assert!(text.contains("/Count 2"));
        assert!(text.contains("AquaSync (East)\\\\West"));
        assert!(text.contains("Unbalanced\\)Paren"));
        // Non-ASCII WinAnsi string is emitted cleanly as PDF hex literal with byte 0xA3 ('£') + "10"
        assert!(text.contains("A33130>") || text.contains("a33130>"));
    }
}
