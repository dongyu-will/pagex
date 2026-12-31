use super::{Font, GlyphId, HashMap, KrillaGlyph, Point, QuestionNumbering, Resources, Surface};
use rustybuzz::{Direction, Face, ShapePlan, UnicodeBuffer};

type GlyphCache = HashMap<char, (Font, KrillaGlyph)>;
type Faces<'a> = HashMap<String, (Font, Face<'a>)>;

fn resolve<'a, 'b>(
    faces: &'a Faces<'b>,
    name: &str,
    ch: char,
) -> Option<(&'a Font, &'a Face<'b>, ttf_parser::GlyphId, u16)> {
    for n in [
        name,
        "Main-Regular",
        "sans",
        "AMS-Regular",
        "Size1-Regular",
        "Math-Italic",
        "CM",
        "Emoji",
    ] {
        if let Some((font, face)) = faces.get(n)
            && let Some(id) = face.glyph_index(ch)
            && let Some(advance) = face.glyph_hor_advance(id)
        {
            return Some((font, face, id, advance));
        }
    }
    None
}

pub(super) struct Fonts<'a> {
    faces: Faces<'a>,
    bold: Option<(Font, Face<'a>)>,
    glyphs: HashMap<String, GlyphCache>,
    fallback: GlyphCache,
    latin: ShapePlan,
    numbers: ShapePlan,
}

impl<'a> Fonts<'a> {
    pub(super) fn new(data: &'a Resources) -> Result<Self, String> {
        let mut faces = Faces::new();
        for (name, bytes) in &data.fonts {
            let face = Face::from_slice(bytes, 0).ok_or_else(|| format!("invalid font {name}"))?;
            let font =
                Font::new(bytes.clone().into(), 0).ok_or_else(|| format!("cannot embed {name}"))?;
            faces.insert(name.clone(), (font, face));
        }
        let sans_bytes = data.sans_regular().ok_or("missing sans font")?;
        if !faces.contains_key("sans") {
            let face = Face::from_slice(sans_bytes, 0).ok_or("invalid sans font")?;
            let font = Font::new(sans_bytes.clone().into(), 0).ok_or("cannot embed sans font")?;
            faces.insert("sans".into(), (font, face));
        }
        let (_, sans) = faces.get("sans").ok_or("missing font sans")?;
        // Prefer an explicit bold sans file; otherwise extract a bold subface from a TTC.
        let bold = if let Some(bold_bytes) = data.sans_bold() {
            let face = Face::from_slice(bold_bytes, 0).ok_or("invalid bold sans font")?;
            let font =
                Font::new(bold_bytes.clone().into(), 0).ok_or("cannot embed bold sans font")?;
            Some((font, face))
        } else {
            (1..ttf_parser::fonts_in_collection(sans_bytes).unwrap_or(1)).find_map(|index| {
                let face = Face::from_slice(sans_bytes, index)?;
                if face.weight().to_number() < 600 || face.is_italic() {
                    return None;
                }
                Some((Font::new(sans_bytes.clone().into(), index)?, face))
            })
        };
        let numbers = ShapePlan::new(sans, Direction::LeftToRight, None, None, &[]);
        let latin = ShapePlan::new(
            sans,
            Direction::LeftToRight,
            Some(rustybuzz::script::LATIN),
            None,
            &[],
        );
        Ok(Self {
            glyphs: faces
                .keys()
                .map(|name| (name.clone(), GlyphCache::new()))
                .collect(),
            fallback: GlyphCache::new(),
            faces,
            bold,
            numbers,
            latin,
        })
    }

    pub(super) fn glyph(&mut self, name: &str, ch: char) -> Result<&(Font, KrillaGlyph), String> {
        // Cache by requested face: the selected fallback can differ for each character.
        let cache = self.glyphs.get_mut(name).unwrap_or(&mut self.fallback);
        if cache.len() >= 1024 {
            cache.clear();
        }
        Ok(match cache.entry(ch) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let (font, _face, id, advance) = resolve(&self.faces, name, ch)
                    .ok_or_else(|| format!("unsupported glyph in formula: {ch}"))?;
                let advance = advance as f32 / font.units_per_em();
                slot.insert((
                    font.clone(),
                    KrillaGlyph::new(
                        GlyphId::new(id.0.into()),
                        advance,
                        0.,
                        0.,
                        0.,
                        0..ch.len_utf8(),
                        None,
                    ),
                ))
            }
        })
    }

    pub(super) fn supports(&self, text: &str) -> bool {
        text.chars()
            .all(|c| self.faces["sans"].1.glyph_index(c).is_some())
    }

    // Bound document labels to the available column, including proportional Latin text.
    pub(super) fn caption(
        &self,
        s: &mut Surface,
        text: &str,
        at: (f32, f32),
        size: f32,
        width: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let (font, face) = &self.faces["sans"];
        let glyphs = shape(face, font, text, Some(self));
        draw_caption(s, font, &glyphs, text, at, size, width);
    }

    fn emphasis(&self, text: &str) -> &(Font, Face<'a>) {
        self.bold
            .as_ref()
            .filter(|(_, face)| text.chars().all(|c| face.glyph_index(c).is_some()))
            .unwrap_or(&self.faces["sans"])
    }

    pub(super) fn heading(
        &self,
        s: &mut Surface,
        text: &str,
        at: (f32, f32),
        size: f32,
        width: f32,
    ) {
        let (font, face) = self
            .faces
            .get("NotoSerifSC-Bold")
            .filter(|(_, face)| text.chars().all(|c| face.glyph_index(c).is_some()))
            .unwrap_or_else(|| self.emphasis(text));
        let glyphs = shape(face, font, text, None);
        draw_caption(s, font, &glyphs, text, at, size, width);
    }

    pub(super) fn page_number(&self, s: &mut Surface, label: &str) {
        super::color(s, super::RUNNING_TEXT);
        let (font, face) = &self.faces["sans"];
        let glyphs = shape(face, font, label, Some(self));
        let size = 9.;
        let width = glyphs.iter().map(|g| g.x_advance).sum::<f32>() * size;
        let x = super::LEFT + (super::W - width) / 2.;
        s.draw_glyphs(
            Point::from_xy(x, 824.),
            &glyphs,
            font.clone(),
            label,
            size,
            false,
        );
    }

    pub(super) fn number(
        &self,
        s: &mut Surface,
        number: usize,
        baseline: f32,
        style: QuestionNumbering,
    ) {
        let text = style.label(number);
        let (font, face) = self.emphasis(&text);
        let glyphs = shape(face, font, &text, None);
        let em = glyphs.iter().map(|g| g.x_advance).sum::<f32>();
        let size = if em > 0. {
            10.5_f32.min((super::INDENT - 5.) / em)
        } else {
            10.5
        };
        s.draw_glyphs(
            Point::from_xy((super::INDENT - 9. - size * em).max(0.), baseline),
            &glyphs,
            font.clone(),
            &text,
            size,
            false,
        );
    }

    pub(super) fn label(&self, s: &mut Surface, text: &str, x: f32, y: f32) -> Result<(), String> {
        let pos = Point::from_xy(x, y);
        if self.supports(text) {
            let (font, sans) = &self.faces["sans"];
            let glyphs = shape(sans, font, text, Some(self));
            let em = glyphs.iter().map(|g| g.x_advance).sum::<f32>();
            let size = if em > 0. {
                9_f32.min(super::W / em)
            } else {
                9.
            };
            s.draw_glyphs(pos, &glyphs, font.clone(), text, size, false);
            return Ok(());
        }
        const ORDER: [&str; 7] = [
            "sans",
            "Main-Regular",
            "AMS-Regular",
            "Size1-Regular",
            "Math-Italic",
            "CM",
            "Emoji",
        ];
        // A shaping plan belongs to its exact face. Group contiguous runs by resolved font.
        let mut runs: Vec<(&str, &Font, &Face<'a>, String)> = Vec::new();
        for ch in text.chars() {
            let Some((key, font, face)) = ORDER.into_iter().find_map(|n| {
                let (font, face) = self.faces.get(n)?;
                face.glyph_index(ch).map(|_| (n, font, face))
            }) else {
                return Err(format!("unsupported glyph in tag: {ch}"));
            };
            if let Some(last) = runs.last_mut()
                && last.0 == key
            {
                last.3.push(ch);
            } else {
                runs.push((key, font, face, ch.to_string()));
            }
        }
        let shaped: Vec<_> = runs
            .into_iter()
            .map(|(key, font, face, seg)| {
                let glyphs = shape(face, font, &seg, (key == "sans").then_some(self));
                let em = glyphs.iter().map(|g| g.x_advance).sum::<f32>();
                (font, seg, glyphs, em)
            })
            .collect();
        let total_em: f32 = shaped.iter().map(|(_, _, _, em)| *em).sum();
        let size = if total_em > 0. {
            9_f32.min(super::W / total_em)
        } else {
            9.
        };
        let mut cur_x = x;
        for (font, seg, glyphs, em) in shaped {
            s.draw_glyphs(
                Point::from_xy(cur_x, y),
                &glyphs,
                font.clone(),
                &seg,
                size,
                false,
            );
            cur_x += em * size;
        }
        Ok(())
    }
}

// Match Krilla's LTR cluster ranges, including ligatures and multiple glyphs per cluster.
fn draw_caption(
    s: &mut Surface,
    font: &Font,
    glyphs: &[KrillaGlyph],
    text: &str,
    at: (f32, f32),
    size: f32,
    width: f32,
) {
    let em = glyphs.iter().map(|g| g.x_advance).sum::<f32>();
    let size = if em > 0. { size.min(width / em) } else { size };
    s.draw_glyphs(
        Point::from_xy(at.0, at.1),
        glyphs,
        font.clone(),
        text,
        size,
        false,
    );
}

fn shape(face: &Face, font: &Font, text: &str, plans: Option<&Fonts>) -> Vec<KrillaGlyph> {
    let mut buf = UnicodeBuffer::new();
    buf.push_str(text);
    buf.guess_segment_properties();
    buf.set_direction(Direction::LeftToRight);
    let run = match (plans, buf.script()) {
        (Some(plans), rustybuzz::script::LATIN) => {
            rustybuzz::shape_with_plan(face, &plans.latin, buf)
        }
        (Some(plans), rustybuzz::script::UNKNOWN) => {
            rustybuzz::shape_with_plan(face, &plans.numbers, buf)
        }
        _ => rustybuzz::shape(face, &[], buf),
    };
    let em = font.units_per_em();
    let infos = run.glyph_infos();
    let mut end = 0;
    infos
        .iter()
        .zip(run.glyph_positions())
        .enumerate()
        .map(|(i, (info, p))| {
            if i == 0 || info.cluster != infos[i - 1].cluster {
                end = infos[i + 1..]
                    .iter()
                    .find(|next| next.cluster != info.cluster)
                    .map_or(text.len(), |next| next.cluster as usize);
            }
            KrillaGlyph::new(
                GlyphId::new(info.glyph_id),
                p.x_advance as f32 / em,
                p.x_offset as f32 / em,
                p.y_offset as f32 / em,
                p.y_advance as f32 / em,
                info.cluster as usize..end,
                None,
            )
        })
        .collect()
}

impl QuestionNumbering {
    pub(super) fn label(self, n: usize) -> String {
        match self {
            Self::Dot => format!("{n}."),
            Self::Parentheses => format!("({n})"),
        }
    }
}
