//! Embed only glyphs actually used. Keep the original text on each shaped
//! run so reordered matras, conjuncts and ligatures can be copied in logical order.
use super::*;
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use rustybuzz::{Face, UnicodeBuffer};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct GlyphSet {
    codes: BTreeMap<(u16, String), u16>,
    pub(super) glyphs: Vec<(u16, String)>,
}
impl GlyphSet {
    fn code(&mut self, gid: u16, text: &str) -> u16 {
        let key = (gid, text.to_owned());
        if let Some(code) = self.codes.get(&key) {
            return *code;
        }
        let Ok(code) = u16::try_from(self.glyphs.len() + 1) else {
            return 0;
        };
        self.glyphs.push(key.clone());
        self.codes.insert(key, code);
        code
    }
}
pub(super) type Inventory = BTreeMap<usize, GlyphSet>;
const FONTS: &[(&str, &[u8])] = &[
    ("NotoSans", include_bytes!("../../../fonts/NotoSans.ttf")),
    (
        "NotoSansDevanagari",
        include_bytes!("../../../fonts/NotoSansDevanagari.ttf"),
    ),
    (
        "NotoSansBengali",
        include_bytes!("../../../fonts/NotoSansBengali.ttf"),
    ),
    (
        "NotoSansGujarati",
        include_bytes!("../../../fonts/NotoSansGujarati.ttf"),
    ),
    (
        "NotoSansTamil",
        include_bytes!("../../../fonts/NotoSansTamil.ttf"),
    ),
    (
        "NotoSansTelugu",
        include_bytes!("../../../fonts/NotoSansTelugu.ttf"),
    ),
    (
        "NotoSansKannada",
        include_bytes!("../../../fonts/NotoSansKannada.ttf"),
    ),
];
const NAMES: [&[u8]; 7] = [
    b"Latin", b"Deva", b"Beng", b"Gujr", b"Taml", b"Telu", b"Knda",
];

fn script(c: char) -> usize {
    match c as u32 {
        0x900..=0x97f => 1,
        0x980..=0x9ff => 2,
        0xa80..=0xaff => 3,
        0xb80..=0xbff => 4,
        0xc00..=0xc7f => 5,
        0xc80..=0xcff => 6,
        _ => 0,
    }
}

pub(super) fn layout(
    mut layer: Option<&mut PdfLayer>,
    size: f32,
    text: &str,
    x: f32,
    y: f32,
) -> f32 {
    use unicode_segmentation::UnicodeSegmentation;
    let mut pen = 0.0;
    let mut rest = text;
    while !rest.is_empty() {
        let idx = script(rest.chars().next().unwrap());
        let end = rest
            .grapheme_indices(true)
            .find(|(_, g)| script(g.chars().next().unwrap()) != idx)
            .map_or(rest.len(), |(i, _)| i);
        let (run, next) = rest.split_at(end);
        rest = next;
        let face = Face::from_slice(FONTS[idx].1, 0).expect("bundled Noto font");
        let scale = size / face.units_per_em() as f32;
        let mut input = UnicodeBuffer::new();
        input.push_str(run);
        input.guess_segment_properties();
        let shaped = rustybuzz::shape(&face, &[], input);
        if let Some(out) = layer.as_deref_mut() {
            out.content
                .begin_marked_content_with_properties(Name(b"Span"))
                .properties()
                .actual_text(TextStr(run));
        }
        let infos = shaped.glyph_infos();
        for (n, (glyph, pos)) in infos.iter().zip(shaped.glyph_positions()).enumerate() {
            if let Some(out) = layer.as_deref_mut() {
                let gid = glyph.glyph_id as u16;
                let start = glyph.cluster as usize;
                let end = infos[n + 1..]
                    .iter()
                    .find(|g| g.cluster > glyph.cluster)
                    .map_or(run.len(), |g| g.cluster as usize);
                // Map each logical character exactly once, even when one glyph
                // represents a ligature or appears in several different clusters.
                let offset = infos[..n]
                    .iter()
                    .rev()
                    .take_while(|g| g.cluster == glyph.cluster)
                    .count();
                let cluster = &run[start..end];
                let mut chars = cluster.chars().skip(offset);
                let logical = if infos.get(n + 1).is_some_and(|g| g.cluster == glyph.cluster) {
                    chars.next().map(|c| c.to_string()).unwrap_or_default()
                } else {
                    chars.collect()
                };
                let cid = out.used.entry(idx).or_default().code(gid, &logical);
                out.content
                    .begin_text()
                    .set_font(Name(NAMES[idx]), size)
                    .next_line(
                        x * MM_TO_PT + pen + pos.x_offset as f32 * scale,
                        y * MM_TO_PT + pos.y_offset as f32 * scale,
                    )
                    .show(Str(&cid.to_be_bytes()))
                    .end_text();
            }
            pen += pos.x_advance as f32 * scale;
        }
        if let Some(out) = layer.as_deref_mut() {
            out.content.end_marked_content();
        }
    }
    pen / MM_TO_PT
}

pub(super) fn embed(pdf: &mut Pdf, alloc: &mut Ref, used: Inventory) -> Vec<(Name<'static>, Ref)> {
    let mut resources = Vec::new();
    for (idx, set) in used {
        let glyphs = set.glyphs;
        let (family, bytes) = FONTS[idx];
        let face = Face::from_slice(bytes, 0).expect("bundled Noto font");
        let scale = 1000.0 / face.units_per_em() as f32;
        let mapper = subsetter::GlyphRemapper::new_from_glyphs_sorted(
            &glyphs.iter().map(|g| g.0).collect::<Vec<_>>(),
        );
        let font = alloc.bump();
        let cid = alloc.bump();
        let desc = alloc.bump();
        let program = alloc.bump();
        let mapping = alloc.bump();
        let unicode = alloc.bump();
        let subset = subsetter::subset(bytes, 0, &mapper).ok();
        let font_name = if subset.is_some() {
            format!("HISABX+{family}-Regular")
        } else {
            format!("{family}-Regular")
        };
        let name = Name(font_name.as_bytes());
        let data = subset.as_deref().unwrap_or(bytes);
        pdf.stream(program, data)
            .pair(Name(b"Length1"), data.len() as i32);
        let bounds = face.global_bounding_box();
        pdf.font_descriptor(desc)
            .name(name)
            .flags(FontFlags::SYMBOLIC)
            .bbox(Rect::new(
                bounds.x_min as f32 * scale,
                bounds.y_min as f32 * scale,
                bounds.x_max as f32 * scale,
                bounds.y_max as f32 * scale,
            ))
            .ascent(face.ascender() as f32 * scale)
            .descent(face.descender() as f32 * scale)
            .cap_height(face.capital_height().unwrap_or(face.ascender()) as f32 * scale)
            .italic_angle(0.0)
            .stem_v(80.0)
            .font_file2(program);
        let mut cmap = UnicodeCmap::<u16>::new(
            Name(b"HisabUnicode"),
            SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"UCS"),
                supplement: 0,
            },
        );
        let mut ids = vec![0u8; 2 * (glyphs.len() + 1)];
        let mut descendant = pdf.cid_font(cid);
        descendant
            .subtype(CidFontType::Type2)
            .base_font(name)
            .font_descriptor(desc)
            .system_info(SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"Identity"),
                supplement: 0,
            })
            .cid_to_gid_map_stream(mapping);
        let mut widths = descendant.widths();
        for (n, (gid, text)) in glyphs.into_iter().enumerate() {
            let code = (n + 1) as u16;
            let i = code as usize * 2;
            let mapped = if subset.is_some() {
                mapper.get(gid).unwrap_or(0)
            } else {
                gid
            };
            ids[i..i + 2].copy_from_slice(&mapped.to_be_bytes());
            widths.consecutive(
                code,
                [face
                    .glyph_hor_advance(rustybuzz::ttf_parser::GlyphId(gid))
                    .unwrap_or(0) as f32
                    * scale],
            );
            cmap.pair_with_multiple(code, text.chars().take(60));
        }
        widths.finish();
        descendant.finish();
        pdf.stream(mapping, &ids);
        pdf.stream(unicode, &cmap.finish());
        pdf.type0_font(font)
            .base_font(name)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid)
            .to_unicode(unicode);
        resources.push((Name(NAMES[idx]), font));
    }
    resources
}
