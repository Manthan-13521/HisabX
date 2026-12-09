//! Shared document layout for Hisab offline PDF exports (matching AquaSync's ReportPdf/ReportTable format).

use super::pdf::{wrap_text, PdfDoc, PdfFont, PdfLayer};
use chrono::NaiveDate;

pub(crate) const LEFT: f32 = 14.0;
pub(crate) const BOTTOM: f32 = 19.0;
const LINE: f32 = 4.75;
const BODY: f32 = 11.0;
const PAD: f32 = 2.25;

pub(crate) fn display_date(value: &str) -> String {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map(|date| date.format("%d %b %Y").to_string())
        .unwrap_or_else(|_| value.to_owned())
}

pub(crate) fn period_label(start: Option<&str>, end: Option<&str>) -> String {
    let start = start.filter(|v| !v.trim().is_empty()).map(display_date);
    let end = end.filter(|v| !v.trim().is_empty()).map(display_date);
    match (start, end) {
        (Some(start), Some(end)) => format!("{start} to {end}"),
        (Some(start), None) => format!("From {start}"),
        (None, Some(end)) => format!("Up to {end}"),
        (None, None) => "All dates".to_owned(),
    }
}

pub(crate) struct ReportPdf {
    doc: PdfDoc,
    pub layer: PdfLayer,
    business: String,
    title: String,
    period: String,
    pub right: f32,
    top: f32,
    pub y: f32,
    page: usize,
}

impl ReportPdf {
    pub(crate) fn new(business: &str, title: &str, period: &str, landscape: bool) -> Self {
        let (right, top) = if landscape {
            (283.0, 196.0)
        } else {
            (196.0, 283.0)
        };
        Self {
            doc: PdfDoc::a4(title, landscape),
            layer: PdfLayer::new(),
            business: business.to_owned(),
            title: title.to_owned(),
            period: period.to_owned(),
            right,
            top,
            y: top,
            page: 1,
        }
    }

    pub(crate) fn heading(&mut self) {
        self.y -= 4.0;
        if !self.business.is_empty() {
            self.paragraph(PdfFont::Bold, 24.0, &self.business.clone());
            self.y -= 1.0;
        }
        self.paragraph(PdfFont::Bold, 19.0, &self.title.clone());
        if !self.period.is_empty() {
            self.paragraph(PdfFont::Regular, BODY, &self.period.clone());
        }
        self.rule();
        self.y -= 4.0;
    }

    pub(crate) fn rule(&mut self) {
        self.layer.draw_line(LEFT, self.y, self.right, self.y);
        self.y -= 4.0;
    }

    pub(crate) fn reserve(&mut self, height: f32) {
        if self.y - height < BOTTOM {
            self.next_page();
        }
    }

    pub(crate) fn paragraph(&mut self, font: PdfFont, size: f32, text: &str) {
        let step = size / 2.85 + 1.0;
        for line in wrap_text(font, size, self.right - LEFT, text) {
            self.reserve(step + 2.0);
            self.layer.write_text(font, size, LEFT, self.y, &line);
            self.y -= step;
        }
    }

    fn footer(&mut self) {
        self.layer.draw_line(LEFT, 15.0, self.right, 15.0);
        self.layer.write_right(
            PdfFont::Regular,
            9.0,
            self.right,
            10.0,
            &format!("Page {}", self.page),
        );
    }

    pub(crate) fn next_page(&mut self) {
        self.footer();
        let previous = std::mem::replace(&mut self.layer, PdfLayer::new());
        self.layer = self.doc.finish_page_and_next(previous);
        self.page += 1;
        self.y = self.top;
        self.paragraph(PdfFont::Bold, 11.0, &self.business.clone());
        self.paragraph(
            PdfFont::Regular,
            10.0,
            &format!("{} | {}", self.title, self.period),
        );
        self.rule();
    }

    pub(crate) fn page_num(&self) -> usize {
        self.page
    }

    pub(crate) fn available_height(&self) -> f32 {
        (self.y - BOTTOM).max(0.0)
    }

    pub(crate) fn body_capacity(&self) -> f32 {
        self.top - BOTTOM - 18.0
    }

    pub(crate) fn finish(mut self) -> Vec<u8> {
        self.footer();
        self.doc.finish(self.layer)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Column {
    pub label: &'static str,
    pub weight: f32,
    pub right: bool,
    pub bold: bool,
}

impl Column {
    pub(crate) const fn text(label: &'static str, weight: f32) -> Self {
        Self {
            label,
            weight,
            right: false,
            bold: false,
        }
    }

    pub(crate) const fn number(label: &'static str, weight: f32) -> Self {
        Self {
            label,
            weight,
            right: true,
            bold: false,
        }
    }

    pub(crate) const fn emphasized(mut self) -> Self {
        self.bold = true;
        self
    }
}

pub(crate) struct ReportTable<'a> {
    caption: &'a str,
    columns: &'a [Column],
    painted_page: usize,
    row_index: usize,
}

impl<'a> ReportTable<'a> {
    pub(crate) fn new(caption: &'a str, columns: &'a [Column]) -> Self {
        Self {
            caption,
            columns,
            painted_page: 0,
            row_index: 0,
        }
    }

    fn cells(&self, values: &[String], widths: &[f32], size: f32, bold: bool) -> Vec<Vec<String>> {
        self.columns
            .iter()
            .zip(widths)
            .enumerate()
            .map(|(index, (column, width))| {
                let font = if bold || column.bold {
                    PdfFont::Bold
                } else {
                    PdfFont::Regular
                };
                wrap_text(
                    font,
                    size,
                    width - 2.0 * PAD,
                    values.get(index).map_or("", String::as_str),
                )
            })
            .collect()
    }

    fn draw_band(
        &self,
        report: &mut ReportPdf,
        widths: &[f32],
        cells: &[Vec<String>],
        range: std::ops::Range<usize>,
        size: f32,
        bold: bool,
        gray: Option<f32>,
    ) {
        let height = (range.len() as f32) * LINE + 2.0 * PAD;
        if let Some(gray) = gray {
            report
                .layer
                .fill_gray(LEFT, report.y - height, report.right - LEFT, height, gray);
        }
        let mut left = LEFT;
        for ((column, width), lines) in self.columns.iter().zip(widths).zip(cells) {
            let font = if bold || column.bold {
                PdfFont::Bold
            } else {
                PdfFont::Regular
            };
            for (index, offset) in range.clone().enumerate() {
                let Some(line) = lines.get(offset) else {
                    continue;
                };
                let y = report.y - PAD - 3.25 - index as f32 * LINE;
                if column.right {
                    report
                        .layer
                        .write_right(font, size, left + width - PAD, y, line);
                } else {
                    report.layer.write_text(font, size, left + PAD, y, line);
                }
            }
            left += width;
        }
        report.y -= height;
        report
            .layer
            .draw_line(LEFT, report.y, report.right, report.y);
    }

    pub(crate) fn keep_with_total(&self, report: &mut ReportPdf, row: &[String], total: &[String]) {
        let total_weight: f32 = self.columns.iter().map(|column| column.weight).sum();
        let widths: Vec<_> = self
            .columns
            .iter()
            .map(|column| (report.right - LEFT) * column.weight / total_weight)
            .collect();
        let body = self.cells(row, &widths, BODY, false);
        let summary = self.cells(total, &widths, BODY, true);
        let height = [body, summary]
            .iter()
            .map(|cells| {
                cells.iter().map(Vec::len).max().unwrap_or(1).max(1) as f32 * LINE + 2.0 * PAD
            })
            .sum::<f32>();
        if self.painted_page == report.page && height < (report.top - BOTTOM) * 0.6 {
            report.reserve(height);
        }
    }

    pub(crate) fn row(&mut self, report: &mut ReportPdf, values: &[String], total: bool) {
        let extent = report.right - LEFT;
        let total_weight: f32 = self.columns.iter().map(|column| column.weight).sum();
        let widths: Vec<_> = self
            .columns
            .iter()
            .map(|column| extent * column.weight / total_weight)
            .collect();
        let cells = self.cells(values, &widths, BODY, total);
        let lines = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let headings: Vec<_> = self
            .columns
            .iter()
            .map(|column| column.label.to_owned())
            .collect();
        let header = self.cells(&headings, &widths, 10.0, true);
        let header_lines = header.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let header_height = header_lines as f32 * LINE + 2.0 * PAD;
        let caption_height = if self.caption.is_empty() {
            0.0
        } else {
            let lines = wrap_text(PdfFont::Bold, 13.0, extent, self.caption);
            lines.len() as f32 * (13.0 / 2.85 + 1.0) + 2.0
        };
        let row_height = lines as f32 * LINE + 2.0 * PAD;
        let available = report.top - BOTTOM - header_height - caption_height - 27.0;
        let desired = if row_height <= available {
            row_height
        } else {
            LINE + 2.0 * PAD
        };
        let first_header = if self.painted_page == report.page {
            0.0
        } else {
            header_height + caption_height
        };
        report.reserve(desired + first_header);
        let mut offset = 0usize;
        while offset < lines {
            if self.painted_page != report.page {
                if !self.caption.is_empty() {
                    report.paragraph(PdfFont::Bold, 13.0, self.caption);
                    report.y -= 2.0;
                }
                self.draw_band(
                    report,
                    &widths,
                    &header,
                    0..header_lines,
                    10.0,
                    true,
                    Some(0.91),
                );
                self.painted_page = report.page;
            }
            let remaining = ((report.y - BOTTOM - 2.0 * PAD) / LINE).floor().max(0.0) as usize;
            if remaining == 0 {
                report.next_page();
                continue;
            }
            let end = (offset + remaining).min(lines);
            let gray = if total {
                Some(0.92)
            } else if self.row_index % 2 == 1 {
                Some(0.975)
            } else {
                None
            };
            self.draw_band(report, &widths, &cells, offset..end, BODY, total, gray);
            offset = end;
            if offset < lines {
                report.next_page();
            }
        }
        self.row_index += 1;
    }
}
