//! Paginate laid-out questions and draw the document with optional prepared forms.
mod book;
mod fonts;
mod formula;
mod typeset;

use super::input::{AnswerColumns, Density, Edition, Part, Question, QuestionNumbering};
use super::resources::Resources;
use book::Book;
use fonts::Fonts;
use formula::{Formulas, math};
use krilla::forms::{FormBuilder, FormLibrary, PreparedForm};
use krilla::{
    Document, PageCompression, SerializeSettings,
    color::luma,
    geom::{PathBuilder, Point, Rect, Size, Transform},
    page::PageSettings,
    paint::Fill,
    surface::Surface,
    text::{Font, GlyphId, KrillaGlyph},
};
use krilla_svg::SurfaceExt;
use ratex_types::DisplayList as DL;
use std::{collections::HashMap, sync::Arc};
use typeset::{Content, Typesetter};

const W: f32 = 515.9;
const KEY_GAP: f32 = 20.;
const KEY_WIDTH: f32 = (W - KEY_GAP) / 2.;
const INDENT: f32 = 32.;
const LEFT: f32 = 39.69;

// DeviceGray levels for black text, dividers and page numbers.
const INK: u8 = 0;
const RULE: u8 = 146;
const RUNNING_TEXT: u8 = 72;

fn color(s: &mut Surface, lightness: u8) {
    s.set_fill(Some(Fill {
        paint: luma::Color::new(lightness).into(),
        ..Default::default()
    }));
}

fn rect(s: &mut Surface, x: f32, y: f32, w: f32, h: f32) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let mut b = PathBuilder::new();
        b.push_rect(r);
        s.draw_path(&b.finish().unwrap());
    }
}

enum Obj {
    Text(Arc<String>, Font, Vec<KrillaGlyph>),
    Eq(Arc<DL>),
    Fig(Arc<usvg::Tree>, Size, Vec<(f32, f32, f32, Arc<DL>)>),
    Image(krilla::image::Image, Size),
}

struct Span {
    obj: Obj,
    x: f32,
    z: f32,
    up: f32,
}

struct Line {
    width: f32,
    spans: Vec<Span>,
    up: f32,
    down: f32,
}

struct PreparedBank {
    library: FormLibrary,
    bodies: HashMap<Vec<Part>, PreparedBody>,
}

const PAGE_HEIGHT: f32 = 756.;
const MIN_GAP: f32 = 34.;
struct Item {
    index: usize,
    tag: String,
    body: Body,
    heading: bool,
    space: Option<f32>,
}

impl Item {
    fn height(&self) -> f32 {
        height(&self.body)
            + self.space.unwrap_or_default()
            + if self.heading { book::BAND } else { 0. }
    }
    fn scale(&self) -> f32 {
        let room = if self.heading {
            747. - book::BAND
        } else {
            747.
        };
        ((room - self.space.unwrap_or_default()) / height(&self.body)).min(1.)
    }
}

fn gap(qs: &[Item]) -> f32 {
    if qs[0].space.is_some() {
        return 0.;
    }
    let free = PAGE_HEIGHT - qs.iter().map(Item::height).sum::<f32>();
    (free / qs.len().saturating_sub(1).max(1) as f32).clamp(MIN_GAP, 46.)
}

fn page(
    doc: &mut Document,
    f: &mut Fonts,
    qs: &[Item],
    n: usize,
    book: Option<&Book>,
) -> Result<(), String> {
    let settings = PageSettings::from_wh(595.28, 841.89).unwrap();
    let mut p = doc.start_page_with(settings);
    let mut s = p.surface();
    let label = book.map_or_else(|| n.to_string(), |b| b.question_page_label(n));
    f.page_number(&mut s, &label);
    let mut y = 42.6;
    let spacing = gap(qs);
    let mut links = Vec::new();
    for q in qs {
        if q.heading {
            book.unwrap().heading(&mut s, f, q.index, y);
            y += book::BAND;
        }
        let r = q.scale();
        s.push_transform(&Transform::from_row(r, 0., 0., r, LEFT, y));
        let numbered = book.is_some() || bank_tag(&q.tag);
        let draw_res = (|| -> Result<f32, String> {
            if numbered {
                let baseline = match &q.body {
                    Body::Form(body) => body.baseline,
                    Body::Lines(lines) => first_baseline(lines),
                };
                color(&mut s, INK);
                f.number(
                    &mut s,
                    q.index + 1,
                    baseline,
                    book.map(Book::numbering).unwrap_or_default(),
                );
                if let Some(a) =
                    book.and_then(|b| b.answer_link(q.index, LEFT, y + baseline * r, r))
                {
                    links.push(a);
                }
                // Move the former tag row below the body without changing the measured advance.
                s.push_transform(&Transform::from_translate(INDENT, 4. - BODY_TOP));
            } else {
                color(&mut s, INK);
                f.label(&mut s, &q.tag, 0., 9.)?;
            }
            let res = match &q.body {
                Body::Form(body) => {
                    s.draw_prepared(&body.form);
                    Ok(body.advance)
                }
                Body::Lines(lines) => paint_body(&mut s, f, lines),
            };
            if numbered {
                s.pop();
            }
            res
        })();
        s.pop();
        let advance = draw_res.map_err(|e| format!("question {}: {e}", q.index + 1))?;
        y += advance * r + spacing + q.space.unwrap_or_default();
    }
    drop(s);
    for link in links {
        p.add_annotation(link);
    }
    if book.is_some_and(Book::has_contents) {
        p.add_annotation(book::contents_link());
    }
    Ok(())
}

fn bank_tag(tag: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    tag.split_once(" / Q")
        .is_some_and(|(n, id)| digits(n) && digits(id))
}

const BODY_TOP: f32 = 14.;
fn first_baseline(lines: &[Line]) -> f32 {
    4. + lines.first().map_or(10., |line| line.up.clamp(9., 19.))
}

fn paint_body(s: &mut Surface, f: &mut Fonts, ls: &[Line]) -> Result<f32, String> {
    let mut dy = BODY_TOP;
    for l in ls {
        dy += l.up;
        for a in &l.spans {
            match &a.obj {
                Obj::Text(t, face, glyphs) => {
                    color(s, INK);
                    s.draw_glyphs(
                        Point::from_xy(a.x, dy - a.up),
                        glyphs,
                        face.clone(),
                        t,
                        a.z,
                        false,
                    )
                }
                Obj::Eq(d) => math(s, f, d, a.x, dy - a.up, a.z)?,
                Obj::Fig(tree, size, labels) => {
                    s.push_transform(&Transform::from_translate(a.x, dy - a.up));
                    let res = (|| -> Result<(), String> {
                        s.draw_svg(tree, *size, Default::default())
                            .ok_or_else(|| "SVG paint failure".to_string())?;
                        for (x, y, z, d) in labels {
                            let size = z * a.z;
                            math(
                                s,
                                f,
                                d,
                                x * a.z - d.width as f32 * size / 2.,
                                y * a.z - d.total_height() as f32 * size / 2.,
                                size,
                            )?;
                        }
                        Ok(())
                    })();
                    s.pop();
                    res?;
                }
                Obj::Image(image, size) => {
                    s.push_transform(&Transform::from_translate(a.x, dy - a.up));
                    s.draw_image(image.clone(), *size);
                    s.pop();
                }
            }
        }
        dy += l.down + 5.;
    }
    Ok(dy)
}

// Preserve both rounding orders: pagination sums heights, painting advances the baseline.
#[derive(Clone)]
struct PreparedBody {
    baseline: f32,
    height: f32,
    advance: f32,
    form: PreparedForm,
}

enum Body {
    Lines(Vec<Line>),
    Form(PreparedBody),
}

fn height(body: &Body) -> f32 {
    match body {
        Body::Lines(lines) => line_height(lines),
        Body::Form(body) => body.height,
    }
}

fn line_height(ls: &[Line]) -> f32 {
    BODY_TOP + ls.iter().map(|l| l.up + l.down + 5.).sum::<f32>()
}
type Batch = Vec<Item>;
const BATCH: usize = 8;
fn prepare<'a>(
    engine: &mut Typesetter,
    rows: &'a [Question],
    i: usize,
    formulas: &mut Formulas<'a>,
) -> Result<Batch, String> {
    rows.iter()
        .enumerate()
        .map(|(j, q)| {
            let item = |body| Item {
                index: i * BATCH + j,
                tag: q.tag.clone(),
                body,
                heading: false,
                space: None,
            };
            if let Some(body) = engine
                .bank
                .as_ref()
                .and_then(|bank| bank.bodies.get(&q.parts))
            {
                return Ok(item(Body::Form(body.clone())));
            }
            let ls = engine
                .question(&q.parts, formulas)
                .map_err(|e| format!("question {}: {e}", i * BATCH + j + 1))?;
            Ok(item(Body::Lines(ls)))
        })
        .collect()
}

// The render batch is a scheduling boundary only. Keep one unpainted page
// for balancing a short final page without retaining the entire book.
struct Pages<'a, F> {
    book: Option<&'a Book<'a>>,
    emit: F,
    previous: Batch,
    current: Batch,
    used: f32,
    min_gap: f32,
    number: usize,
}
impl<'a, F: FnMut(&[Item], usize) -> Result<(), String>> Pages<'a, F> {
    fn new(book: Option<&'a Book<'a>>, emit: F) -> Self {
        Self {
            book,
            emit,
            previous: vec![],
            current: vec![],
            used: 0.,
            min_gap: if book.and_then(Book::space).is_some() {
                0.
            } else {
                MIN_GAP
            },
            number: 0,
        }
    }
    fn flush(&mut self) -> Result<(), String> {
        if !self.previous.is_empty() {
            self.number += 1;
            (self.emit)(&self.previous, self.number)?;
        }
        self.previous = std::mem::take(&mut self.current);
        self.used = 0.;
        Ok(())
    }
    fn push(&mut self, batch: Batch) -> Result<(), String> {
        for mut q in batch {
            q.space = self.book.and_then(Book::space);
            q.heading = self.book.is_some_and(|b| b.starts_chapter(q.index));
            let h = q.height();
            if !self.current.is_empty() && self.used + h > PAGE_HEIGHT {
                self.flush()?;
            }
            self.used += h + self.min_gap;
            self.current.push(q);
        }
        Ok(())
    }
    fn finish(mut self) -> Result<(), String> {
        if self.used < PAGE_HEIGHT * 0.4 {
            let mut prev = self
                .previous
                .iter()
                .map(|q| q.height() + self.min_gap)
                .sum::<f32>();
            while self.previous.len() > 1 {
                let h = self.previous.last().unwrap().height() + self.min_gap;
                if self.used + h >= prev || self.used + h - self.min_gap > PAGE_HEIGHT {
                    break;
                }
                prev -= h;
                self.used += h;
                self.current.insert(0, self.previous.pop().unwrap());
            }
        }
        self.flush()?;
        self.flush()
    }
}

pub struct Engine<'a> {
    data: &'a Resources,
    fonts: Fonts<'a>,
    layout: Typesetter,
    compression: PageCompression,
}
impl<'a> Engine<'a> {
    pub fn new(data: &'a Resources, compression: PageCompression) -> Result<Self, String> {
        Ok(Self {
            data,
            compression,
            fonts: Fonts::new(data)?,
            layout: Typesetter::new(data)?,
        })
    }
    // Only immutable form bytes, glyph metadata and question keys cross workers.
    pub fn fork(&self) -> Result<Self, String> {
        let mut worker = Self::new(self.data, self.compression)?;
        worker.layout.bank = self.layout.bank.clone();
        Ok(worker)
    }

    pub fn preload(&mut self, rows: Vec<Question>, subset_fonts: bool) -> Result<usize, String> {
        let mut builder = if subset_fonts {
            FormBuilder::with_font_subsetting()
        } else {
            FormBuilder::default()
        };
        let mut formulas = Formulas::default();
        let mut forms = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, q) in rows.iter().enumerate() {
            if q.parts
                .iter()
                .any(|p| matches!(p, Part::Figure(_) | Part::Image(_)))
                || !seen.insert(q.parts.as_slice())
            {
                continue;
            }
            let lines = self
                .layout
                .question(&q.parts, &mut formulas)
                .map_err(|e| format!("preload question {}: {e}", i + 1))?;
            let mut paint_res = Ok(0.);
            let form = builder
                .record(|s| {
                    paint_res = paint_body(s, &mut self.fonts, &lines);
                })
                .map_err(|e| format!("preload question {}: {e}", i + 1))?;
            let advance = paint_res.map_err(|e| format!("preload question {}: {e}", i + 1))?;
            forms.push((
                i,
                PreparedBody {
                    baseline: first_baseline(&lines),
                    height: line_height(&lines),
                    advance,
                    form,
                },
            ));
        }
        drop(seen);
        let library = builder.finish()?;
        let mut rows = rows;
        let bodies: HashMap<_, _> = forms
            .into_iter()
            .map(|(i, f)| (std::mem::take(&mut rows[i].parts), f))
            .collect();
        let count = bodies.len();
        self.layout.bank = Some(Arc::new(PreparedBank { library, bodies }));
        Ok(count)
    }

    pub fn render(
        &mut self,
        rows: Vec<Question>,
        parallel: bool,
        edition: Option<Edition>,
    ) -> Result<Vec<u8>, String> {
        let doc = self.draw(&rows, parallel, edition.as_ref())?;
        // Release parsed questions and solutions before allocating the final PDF.
        drop((rows, edition));
        doc.finish().map_err(|_| "PDF export failed".into())
    }

    fn draw(
        &mut self,
        rows: &[Question],
        parallel: bool,
        edition: Option<&Edition>,
    ) -> Result<Document, String> {
        self.layout.prepare_request_images(rows, edition)?;
        let res = self.draw_inner(rows, parallel, edition);
        self.layout.clear_request_images();
        res
    }

    fn draw_inner(
        &mut self,
        rows: &[Question],
        parallel: bool,
        edition: Option<&Edition>,
    ) -> Result<Document, String> {
        let settings = SerializeSettings {
            page_compression: self.compression,
            grayscale_solid_colors: true,
            ..Default::default()
        };
        let mut doc = match &self.layout.bank {
            Some(bank) => bank.library.document(settings),
            None => Document::new_with(settings),
        };
        let mut book = edition
            .map(|e| Book::new(e, rows.len(), &self.fonts))
            .transpose()?;
        if let Some(b) = &mut book {
            b.front(&mut doc, &mut self.fonts, &mut self.layout, rows)?;
        }
        let mut pages = Pages::new(book.as_ref(), |qs, n| {
            page(&mut doc, &mut self.fonts, qs, n, book.as_ref())
        });
        let layout = &mut self.layout;
        let chunks = rows.chunks(BATCH).enumerate();
        let mut formulas = Formulas::default();
        if parallel {
            // Keep PDF resources shared across pages. Only one batch can wait for painting.
            std::thread::scope(|scope| {
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let producer = scope.spawn(move || -> Result<(), String> {
                    for (i, chunk) in chunks {
                        let batch = prepare(layout, chunk, i, &mut formulas)?;
                        if tx.send(batch).is_err() {
                            return Err("painting stopped".into());
                        }
                    }
                    Ok(())
                });
                let mut paint_err = Ok(());
                for batch in &rx {
                    if let Err(e) = pages.push(batch) {
                        paint_err = Err(e);
                        break;
                    }
                }
                drop(rx);
                let produced = match producer.join() {
                    Ok(res) => res,
                    Err(payload) => std::panic::resume_unwind(payload),
                };
                paint_err?;
                produced
            })?;
        } else {
            for (i, chunk) in chunks {
                pages.push(prepare(layout, chunk, i, &mut formulas)?)?;
            }
        }
        pages.finish()?;
        if let Some(b) = book {
            b.appendix(&mut doc, &mut self.fonts, &mut self.layout)?;
            b.notes_appendix(&mut doc, &mut self.fonts, &mut self.layout)?;
        }
        Ok(doc)
    }
}
