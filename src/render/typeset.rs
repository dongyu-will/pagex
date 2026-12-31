//! Shape text and inline math, break paragraphs and arrange answer choices.
use super::{
    AnswerColumns, Font, Formulas, GlyphId, INDENT, KEY_WIDTH, KrillaGlyph, Line, Obj, Part,
    PreparedBank, Resources, Size, Span, W,
};
use parley::{
    FontContext, FontFamily, InlineBox, LayoutContext, LineHeight, PositionedLayoutItem,
    StyleProperty, VerticalAlign,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

const MAX_IMAGE_PIXELS: u64 = 8_000_000;
const MAX_REQUEST_IMAGE_PIXELS: u64 = 64_000_000;
const MAX_REQUEST_IMAGES: usize = 128;

const CLOSE: &str = "，。；、：！？）】》」』”’％";
const OPEN: &str = "（【《「『“‘";

pub(super) enum Content {
    Question,
    AnswerKey(AnswerColumns),
    Solution,
}

pub(super) struct Typesetter {
    figures: HashMap<String, Arc<usvg::Tree>>,
    fonts: FontContext,
    family_stack: String,
    cx: LayoutContext<()>,
    pdf: HashMap<(u64, u32), Font>,
    images: HashMap<Arc<Vec<u8>>, krilla::image::Image>,
    image_pixels: u64,
    pub(super) bank: Option<Arc<PreparedBank>>,
}

impl Typesetter {
    pub(super) fn new(data: &Resources) -> Result<Self, String> {
        let mut fonts = FontContext::new();
        let mut families = Vec::new();
        let entries = [
            ("NotoSerifSC-Regular", data.fonts.get("NotoSerifSC-Regular")),
            ("sans", data.sans_regular()),
            ("Main-Regular", data.fonts.get("Main-Regular")),
            ("CM", data.fonts.get("CM")),
        ];
        for (name, bytes) in entries {
            if name == "NotoSerifSC-Regular" && bytes.is_none() {
                continue;
            }
            let blob = parley::fontique::Blob::new(
                bytes.ok_or_else(|| format!("missing font {name}"))?.clone(),
            );
            let registered = fonts.collection.register_fonts(blob, None);
            if registered.is_empty() {
                return Err(format!("cannot register {name}"));
            }
            for (family_id, _) in registered {
                if let Some(family_name) = fonts.collection.family_name(family_id)
                    && !families.iter().any(|existing| existing == family_name)
                {
                    families.push(family_name.to_owned());
                }
            }
        }
        Ok(Self {
            figures: data.figures.clone(),
            fonts,
            family_stack: families.join(", "),
            cx: LayoutContext::new(),
            pdf: HashMap::new(),
            images: HashMap::new(),
            image_pixels: 0,
            bank: None,
        })
    }
    pub(super) fn clear_request_images(&mut self) {
        self.images.clear();
        self.image_pixels = 0;
    }
    pub(super) fn prepare_request_images<'a>(
        &mut self,
        rows: &'a [super::Question],
        edition: Option<&'a super::Edition>,
    ) -> Result<(), String> {
        self.clear_request_images();
        let mut seen: HashSet<&'a [u8]> = HashSet::new();
        let mut total_pixels: u64 = 0;
        let mut check_parts = |parts: &'a [Part]| -> Result<(), String> {
            for p in parts {
                if let Part::Image(img) = p
                    && seen.insert(img.data.as_slice())
                {
                    if seen.len() > MAX_REQUEST_IMAGES {
                        return Err("too many images in request".into());
                    }
                    let (w, h) =
                        krilla::image::Image::raster_dimensions(&img.data, MAX_IMAGE_PIXELS)?;
                    total_pixels = total_pixels
                        .checked_add((w as u64) * (h as u64))
                        .ok_or_else(|| "request image pixel budget exceeded".to_string())?;
                    if total_pixels > MAX_REQUEST_IMAGE_PIXELS {
                        return Err("request image pixel budget exceeded".into());
                    }
                }
            }
            Ok(())
        };
        for q in rows {
            check_parts(&q.parts)?;
        }
        if let Some(ed) = edition {
            if let Some(solutions) = &ed.solutions {
                for s in solutions {
                    check_parts(&s.answer)?;
                    check_parts(&s.explanation)?;
                }
            }
            if let Some(notes) = &ed.notes {
                for note in notes.iter().flatten() {
                    check_parts(note)?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn question<'a>(
        &mut self,
        parts: &'a [Part],
        formulas: &mut Formulas<'a>,
    ) -> Result<Vec<Line>, String> {
        let mut lines = self.prepare(parts, formulas, Content::Question)?;
        for line in &mut lines {
            line.down += 1.;
        }
        Ok(lines)
    }
    fn paragraph(
        &mut self,
        a: &mut Vec<Line>,
        text: &mut String,
        boxes: &mut Vec<(usize, Span, f32, f32)>,
        z: f32,
        center: bool,
        width: f32,
    ) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        let text = Arc::new(std::mem::take(text));
        let mut b = self.cx.ranged_builder(&mut self.fonts, &text, 1., false);
        b.set_line_break_override(Some(&|cx| {
            if CLOSE.contains(cx.after) || OPEN.contains(cx.before) {
                Some(false)
            } else {
                None
            }
        }));
        b.push_default(StyleProperty::FontFamily(FontFamily::Source(
            self.family_stack.as_str().into(),
        )));
        b.push_default(StyleProperty::FontSize(z));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(1.1)));
        for (i, (pos, obj, w, h)) in boxes.iter().enumerate() {
            b.push_inline_box(InlineBox {
                id: i as u64,
                index: *pos,
                width: *w,
                height: *h,
                baseline: Some(obj.up),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        let mut layout = b.build(text.as_str());
        layout.break_all_lines(Some(width));
        let mut objs = boxes
            .drain(..)
            .map(|(_, obj, _, _)| Some(obj))
            .collect::<Vec<_>>();
        for line in layout.lines() {
            let m = line.metrics();
            let off = if center { (width - m.advance) / 2. } else { 0. };
            let mut l = Line {
                width: m.advance,
                spans: vec![],
                up: m.baseline - m.block_min_coord,
                down: m.block_max_coord - m.baseline,
            };
            for item in line.items() {
                match item {
                    PositionedLayoutItem::InlineBox(p) => {
                        let Some(mut obj) = objs.get_mut(p.id as usize).and_then(Option::take)
                        else {
                            return Err("invalid inline box".into());
                        };
                        obj.x = p.x + off + 1.5;
                        obj.up = m.baseline - p.y;
                        l.spans.push(obj)
                    }
                    PositionedLayoutItem::GlyphRun(g) => {
                        let run = g.run();
                        let data = run.font();
                        let key = (data.data.id(), data.index);
                        let font = match self.pdf.entry(key) {
                            std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                let font = Font::new(
                                    data.data.clone().into_raw_parts().0.into(),
                                    data.index,
                                )
                                .ok_or_else(|| "cannot embed text font".to_string())?;
                                e.insert(font).clone()
                            }
                        };
                        let size = run.font_size();
                        let mut glyphs = Vec::<KrillaGlyph>::new();
                        for cluster in run.visual_clusters() {
                            if cluster.is_ligature_continuation() {
                                if let Some(prev) = glyphs.last_mut()
                                    && cluster.text_range().end > prev.text_range.start
                                {
                                    prev.text_range.end = cluster.text_range().end;
                                }
                                continue;
                            }
                            for gl in cluster.glyphs() {
                                if gl.id == 0 {
                                    let sample = text.get(cluster.text_range()).unwrap_or("");
                                    return Err(format!("unsupported text glyph: {sample:?}"));
                                }
                                glyphs.push(KrillaGlyph::new(
                                    GlyphId::new(gl.id),
                                    gl.advance / size,
                                    gl.x / size,
                                    gl.y / size,
                                    0.,
                                    cluster.text_range(),
                                    None,
                                ));
                            }
                        }
                        if glyphs.len() != g.glyphs().count() {
                            return Err("unsupported text shaping".into());
                        }
                        if !glyphs.is_empty() {
                            l.spans.push(Span {
                                obj: Obj::Text(text.clone(), font, glyphs),
                                x: g.offset() + off,
                                z: size,
                                up: m.baseline - g.baseline(),
                            })
                        }
                    }
                }
            }
            if !l.spans.is_empty() {
                a.push(l)
            }
        }
        if !objs.iter().all(Option::is_none) {
            return Err("unsupported text shaping".into());
        }
        Ok(())
    }

    pub(super) fn prepare<'a>(
        &mut self,
        q: &'a [Part],
        formulas: &mut Formulas<'a>,
        content: Content,
    ) -> Result<Vec<Line>, String> {
        let width = match content {
            Content::AnswerKey(AnswerColumns::Two) => KEY_WIDTH - INDENT,
            Content::Question | Content::AnswerKey(AnswerColumns::One) | Content::Solution => {
                W - INDENT
            }
        };
        let mut a = vec![];
        let mut text = String::new();
        let mut boxes = vec![];
        let z = 11.;
        let mut options = Vec::new();
        let mut skip = 0;
        for (j, k) in q.iter().enumerate() {
            match k {
                Part::Block(tex) | Part::Inline(tex) => {
                    let block = matches!(k, Part::Block(_));
                    let d = formulas.get(tex, block)?;
                    let opt = block && ["A. ", "B. ", "C. ", "D. "].contains(&text.as_str());
                    if block && !opt {
                        self.paragraph(&mut a, &mut text, &mut boxes, z, false, width)?;
                    }

                    let next = match q.get(j + 1) {
                        Some(Part::Text(t)) => t.as_str(),
                        _ => "",
                    };
                    let tail = next.trim_start();
                    let punct =
                        &tail[..tail.len() - tail.trim_start_matches(|c| CLOSE.contains(c)).len()];
                    let pad = if opt { 26. } else { 5. };
                    let reserve = (z * punct.chars().count() as f32).min((width - pad) * 0.5);
                    let avail = (width - reserve - pad).max(z);
                    let size = if d.width > 0. {
                        z.min(avail / d.width as f32)
                    } else {
                        z
                    };
                    let w = d.width as f32 * size;
                    let h = d.total_height() as f32 * size;
                    let up = d.height as f32 * size;
                    boxes.push((
                        text.len(),
                        Span {
                            obj: Obj::Eq(d),
                            x: 0.,
                            z: size,
                            up,
                        },
                        w + 3.,
                        h,
                    ));
                    text.push('\u{fffc}');
                    if block && !punct.is_empty() {
                        text.push_str(punct);
                        skip = next.len() - tail.len() + punct.len();
                    }
                    if block {
                        self.paragraph(
                            &mut a,
                            &mut text,
                            &mut boxes,
                            z,
                            !opt && !matches!(content, Content::AnswerKey(_)),
                            width,
                        )?;
                    }
                }

                Part::Figure(v) => {
                    self.paragraph(&mut a, &mut text, &mut boxes, z, false, width)?;
                    let scale = v.scale.min(width / v.width);
                    let w = scale * v.width;
                    let h = scale * v.height;
                    let tree = self.figures.get(&v.key).ok_or("unknown figure")?.clone();
                    let size = Size::from_wh(w, h).ok_or("invalid figure dimensions")?;
                    let mut labels = vec![];
                    for (x, y, z, tex) in &v.labels {
                        labels.push((*x, *y, *z, formulas.get(tex, false)?));
                    }
                    a.push(Line {
                        width,
                        spans: vec![Span {
                            obj: Obj::Fig(tree, size, labels),
                            x: (width - w) / 2.,
                            up: h,
                            z: scale,
                        }],
                        up: h,
                        down: 5.,
                    })
                }

                Part::Image(img) => {
                    self.paragraph(&mut a, &mut text, &mut boxes, z, false, width)?;
                    let image = if let Some(cached) = self.images.get(&img.data) {
                        cached.clone()
                    } else {
                        if self.images.len() >= MAX_REQUEST_IMAGES {
                            return Err("too many images in request".into());
                        }
                        let remaining = MAX_REQUEST_IMAGE_PIXELS.saturating_sub(self.image_pixels);
                        if remaining == 0 {
                            return Err("request image pixel budget exceeded".into());
                        }
                        let decoded = krilla::image::Image::from_raster_grayscale(
                            img.data.clone().into(),
                            MAX_IMAGE_PIXELS.min(remaining),
                            true,
                        )?;
                        let (px_w, px_h) = decoded.size();
                        self.image_pixels = self
                            .image_pixels
                            .saturating_add((px_w as u64) * (px_h as u64));
                        self.images.insert(img.data.clone(), decoded.clone());
                        decoded
                    };
                    let (px_w, px_h) = image.size();
                    let nat_w = px_w as f32 * 0.75;
                    let nat_h = px_h as f32 * 0.75;
                    let max_w = img.max_width.map_or(width, |m| m.min(width));
                    let max_h = img.max_height.unwrap_or(200.).min(500.);
                    let scale = (max_w / nat_w).min(max_h / nat_h).min(1.);
                    let w = nat_w * scale;
                    let h = nat_h * scale;
                    let size = Size::from_wh(w, h).ok_or("invalid image dimensions")?;
                    if let Some(prev) = a.last_mut()
                        && !prev.spans.is_empty()
                        && prev.spans.iter().all(|s| matches!(s.obj, Obj::Image(..)))
                        && prev.width + 8. + w <= width
                    {
                        let x = prev.width + 8.;
                        prev.spans.push(Span {
                            obj: Obj::Image(image, size),
                            x,
                            z: 1.,
                            up: h,
                        });
                        prev.width = x + w;
                        prev.up = prev.up.max(h);
                    } else {
                        a.push(Line {
                            width: w,
                            spans: vec![Span {
                                obj: Obj::Image(image, size),
                                x: 0.,
                                z: 1.,
                                up: h,
                            }],
                            up: h,
                            down: 5.,
                        });
                    }
                }

                Part::Option(v) | Part::Text(v) => {
                    if matches!(k, Part::Option(_)) {
                        self.paragraph(&mut a, &mut text, &mut boxes, z, false, width)?;
                        options.push(a.len());
                    }
                    if v.contains('\u{fffc}')
                        || v.chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                    {
                        return Err("invalid control character in text".into());
                    }
                    let t = &v[std::mem::take(&mut skip)..];
                    for (i, part) in t.split('\n').enumerate() {
                        if i > 0 {
                            self.paragraph(&mut a, &mut text, &mut boxes, z, false, width)?;
                        }
                        let normalized = if part.contains(['\r', '\t']) {
                            let mut s = String::with_capacity(part.len());
                            for c in part.chars() {
                                match c {
                                    '\r' => {}
                                    '\t' => s.push(' '),
                                    _ => s.push(c),
                                }
                            }
                            std::borrow::Cow::Owned(s)
                        } else {
                            std::borrow::Cow::Borrowed(part)
                        };
                        if text.is_empty() {
                            text.push_str(normalized.trim_start())
                        } else {
                            text.push_str(&normalized)
                        }
                    }
                }
            }
        }
        self.paragraph(&mut a, &mut text, &mut boxes, z, false, width)?;

        arrange_options(&mut a, &options, width);
        Ok(a)
    }
}

// Preserve the original paragraph for wrapped choices and figures. Packing
// moves whole shaped lines, never rescales math or reshapes the answer text.
fn arrange_options(lines: &mut Vec<Line>, starts: &[usize], width: f32) {
    let &[a, b, c, d] = starts else { return };
    if [b, c, d, lines.len()] != [a + 1, a + 2, a + 3, a + 4] {
        return;
    }
    let widest = lines[a..].iter().map(|l| l.width).fold(0., f32::max);
    let Some(cols) = [4, 2]
        .into_iter()
        .find(|&cols| widest + 14. <= width / cols as f32)
    else {
        return;
    };
    let choices = lines.split_off(a);
    for (i, mut line) in choices.into_iter().enumerate() {
        let col = i % cols;
        if col == 0 {
            lines.push(line);
            continue;
        }
        let row = lines.last_mut().unwrap();
        let x = col as f32 * width / cols as f32;
        for span in &mut line.spans {
            span.x += x;
        }
        row.spans.extend(line.spans);
        row.width = x + line.width;
        row.up = row.up.max(line.up);
        row.down = row.down.max(line.down);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(width: f32) -> Line {
        Line {
            width,
            spans: vec![],
            up: 12.,
            down: 4.,
        }
    }

    #[test]
    fn options_fit_the_widest_choice_and_keep_baseline_extents() {
        for (width, count) in [(60., 1), (130., 2), (250., 4)] {
            let mut ls = vec![line(70.), line(40.), line(width), line(40.), line(40.)];
            ls[1].up = 26.;
            ls[2].down = 14.;
            arrange_options(&mut ls, &[1, 2, 3, 4], W);
            assert_eq!(ls.len(), count + 1);
            assert_eq!(ls[0].width, 70.);
            assert_eq!(ls[1].up, 26.);
            if count < 4 {
                assert_eq!(ls[1].down, 14.);
            }
        }
    }
    #[test]
    fn wrapped_options_stay_in_one_column() {
        let mut ls: Vec<_> = (0..5).map(|_| line(42.)).collect();
        arrange_options(&mut ls, &[0, 1, 3, 4], W);
        assert_eq!(ls.len(), 5);
    }
}
