//! Request-local links and a paginated solution appendix. Only page anchors survive
//! the measurement pass, so a whole library of shaped solutions is never retained.
use super::*;
use crate::input::Solution;

const TOP_Y: f32 = 43.;
const END_Y: f32 = 798.;
const SOLUTION_TOP: f32 = 4.;
const EXPLANATION_GAP: f32 = 5.;
const NOTE_GAP: f32 = 8.;
struct Piece {
    x: f32,
    index: usize,
    y: f32,
    answer: Vec<Line>,
    explanation: Vec<Line>,
    note: Vec<Line>,
    note_continued: bool,
    scale: f32,
}

impl Piece {
    fn baseline(&self) -> f32 {
        let first = self
            .answer
            .first()
            .or_else(|| self.explanation.first())
            .or_else(|| self.note.first())
            .unwrap();
        SOLUTION_TOP + first.up.max(9.)
    }
}

// Short explanations stay with their answer. Long ones continue at line boundaries.
fn paginate(
    spec: &Edition,
    solutions: &[Solution],
    include_inline_notes: bool,
    layout: &mut Typesetter,
    mut emit: impl FnMut(usize, &[Piece]) -> Result<(), String>,
) -> Result<(), String> {
    let two_columns = matches!(spec.answer_columns, AnswerColumns::Two);
    let (answer_gap, explanation_gap) = match spec.density {
        Density::Compact => (1., 8.),
        Density::Standard => (4., 17.),
        Density::Spacious => (10., 26.),
    };
    let mut formulas = Formulas::default();
    let mut pieces = Vec::new();
    let mut page = 0;
    let mut y = TOP_Y;
    let mut row = Vec::with_capacity(2);
    for (index, sol) in solutions.iter().enumerate() {
        let context = |e: String| format!("solution {}: {e}", index + 1);
        let answer_only = sol.explanation.is_empty();
        let kind = if answer_only {
            Content::AnswerKey(spec.answer_columns)
        } else {
            Content::Solution
        };
        let mut answer = layout
            .prepare(&sol.answer, &mut formulas, kind)
            .map_err(context)?;
        let lines = if answer_only {
            Vec::new()
        } else {
            let lines = layout
                .prepare(&sol.explanation, &mut formulas, Content::Solution)
                .map_err(context)?;
            if lines.is_empty() {
                return Err(context("empty explanation".into()));
            }
            lines
        };
        if answer.is_empty() {
            return Err(context("empty answer".into()));
        }
        let mut note_lines = if include_inline_notes
            && let Some(parts) = spec
                .notes
                .as_ref()
                .and_then(|n| n.get(index))
                .and_then(Option::as_ref)
        {
            layout
                .prepare(parts, &mut formulas, Content::Solution)
                .map_err(|e| format!("note {}: {e}", index + 1))?
        } else {
            Vec::new()
        }
        .into_iter()
        .peekable();
        let mut started_note = false;
        let mut lines = lines.into_iter().peekable();
        while !answer.is_empty() || lines.peek().is_some() || note_lines.peek().is_some() {
            let mut h = SOLUTION_TOP + line_height(&answer) - BODY_TOP;
            if !answer_only && !answer.is_empty() {
                h += EXPLANATION_GAP;
            }
            let mut explanation = Vec::new();
            while let Some(line) = lines.peek() {
                let step = line.up + line.down + 5.;
                if !explanation.is_empty() && h + step > END_Y - TOP_Y {
                    break;
                }
                h += step;
                explanation.push(lines.next().unwrap());
            }
            let mut note = Vec::new();
            let mut note_continued = false;
            if lines.peek().is_none() && note_lines.peek().is_some() {
                let had_prev = !answer.is_empty() || !explanation.is_empty();
                let gap_before = if had_prev { NOTE_GAP } else { 0. };
                let mut first_line = true;
                while let Some(line) = note_lines.peek() {
                    let step = line.up + line.down + 5.;
                    let extra = if first_line { gap_before } else { 0. };
                    if (had_prev || !note.is_empty()) && h + extra + step > END_Y - TOP_Y {
                        break;
                    }
                    h += extra + step;
                    first_line = false;
                    note.push(note_lines.next().unwrap());
                }
                if !note.is_empty() {
                    note_continued = started_note;
                    started_note = true;
                }
            }
            // Keep both cells together until we know whether the entire row fits.
            row.push((
                Piece {
                    x: if row.is_empty() {
                        0.
                    } else {
                        KEY_WIDTH + KEY_GAP
                    },
                    index,
                    y: 0.,
                    answer: std::mem::take(&mut answer),
                    explanation,
                    note,
                    note_continued,
                    scale: 1.,
                },
                h,
            ));
            if answer_only && two_columns && row.len() == 1 && index + 1 < solutions.len() {
                continue;
            }
            let baseline = row.iter().map(|(p, _)| p.baseline()).fold(0., f32::max);
            let mut height = 0_f32;
            for (piece, cell_height) in &mut row {
                piece.y = baseline - piece.baseline();
                height = height.max(piece.y + *cell_height);
            }
            if !pieces.is_empty() && y + height > END_Y {
                emit(page, &pieces)?;
                pieces.clear();
                page += 1;
                y = TOP_Y;
            }
            let scale = ((END_Y - TOP_Y) / height).min(1.);
            for (mut piece, _) in row.drain(..) {
                piece.y = y + piece.y * scale;
                piece.scale = scale;
                pieces.push(piece);
            }
            y += height * scale
                + if answer_only {
                    answer_gap
                } else {
                    explanation_gap
                };
        }
    }
    if !pieces.is_empty() {
        emit(page, &pieces)?;
    }
    Ok(())
}

fn paginate_notes(
    spec: &Edition,
    layout: &mut Typesetter,
    mut emit: impl FnMut(usize, &[Piece]) -> Result<(), String>,
) -> Result<(), String> {
    let Some(notes) = &spec.notes else {
        return Ok(());
    };
    let item_gap = match spec.density {
        Density::Compact => 8.,
        Density::Standard => 17.,
        Density::Spacious => 26.,
    };
    let mut formulas = Formulas::default();
    let mut pieces = Vec::new();
    let mut page = 0;
    let mut y = TOP_Y;
    for (index, entry) in notes.iter().enumerate() {
        let Some(parts) = entry else { continue };
        let mut note_lines = layout
            .prepare(parts, &mut formulas, Content::Solution)
            .map_err(|e| format!("note {}: {e}", index + 1))?
            .into_iter()
            .peekable();
        if note_lines.peek().is_none() {
            continue;
        }
        let mut continued = false;
        while note_lines.peek().is_some() {
            let mut h = SOLUTION_TOP;
            let mut note = Vec::new();
            while let Some(line) = note_lines.peek() {
                let step = line.up + line.down + 5.;
                if !note.is_empty() && h + step > END_Y - TOP_Y {
                    break;
                }
                h += step;
                note.push(note_lines.next().unwrap());
            }
            if !pieces.is_empty() && y + h > END_Y {
                emit(page, &pieces)?;
                pieces.clear();
                page += 1;
                y = TOP_Y;
            }
            let scale = ((END_Y - TOP_Y) / h).min(1.);
            pieces.push(Piece {
                x: 0.,
                index,
                y,
                answer: Vec::new(),
                explanation: Vec::new(),
                note,
                note_continued: continued,
                scale,
            });
            continued = true;
            y += h * scale + item_gap;
        }
    }
    if !pieces.is_empty() {
        emit(page, &pieces)?;
    }
    Ok(())
}

pub(super) fn measure(
    solutions: &[Solution],
    layout: &mut Typesetter,
    first: usize,
    book: &Book,
) -> Result<(Vec<Anchor>, usize), String> {
    let mut targets = Vec::with_capacity(solutions.len());
    let mut pages = 0;
    paginate(
        book.spec,
        solutions,
        book.inline_notes(),
        layout,
        |page, pieces| {
            pages = pages.max(page + 1);
            for piece in pieces {
                if !piece.answer.is_empty() {
                    targets.push(Anchor {
                        x: if piece.x == 0. {
                            0.
                        } else {
                            LEFT + piece.x - 5.
                        },
                        page: first + page,
                        y: piece.y - 6.,
                    });
                }
            }
            Ok(())
        },
    )?;
    Ok((targets, pages))
}

pub(super) fn measure_notes(
    spec: &Edition,
    layout: &mut Typesetter,
    first: usize,
    _book: &Book,
) -> Result<(HashMap<usize, Anchor>, Option<usize>), String> {
    let mut anchors = HashMap::new();
    let mut first_page = None;
    paginate_notes(spec, layout, |page, pieces| {
        if first_page.is_none() {
            first_page = Some(first + page);
        }
        for piece in pieces {
            if !piece.note_continued {
                anchors.insert(
                    piece.index,
                    Anchor {
                        x: 0.,
                        page: first + page,
                        y: piece.y - 6.,
                    },
                );
            }
        }
        Ok(())
    })?;
    Ok((anchors, first_page))
}

impl Book<'_> {
    pub(super) fn appendix_title(&self) -> &'static str {
        if self
            .spec
            .solutions
            .as_ref()
            .and_then(|s| s.first())
            .is_some_and(|s| !s.explanation.is_empty())
        {
            "参考答案与解析"
        } else {
            "参考答案"
        }
    }
    pub(in crate::render) fn answer_link(
        &self,
        index: usize,
        x: f32,
        baseline: f32,
        scale: f32,
    ) -> Option<Annotation> {
        self.answers
            .get(index)
            .or_else(|| self.notes_anchors.get(&index))
            .map(|a| a.annotation(x, baseline - 12. * scale, INDENT * scale, 16. * scale))
    }

    pub(in crate::render) fn appendix(
        &self,
        doc: &mut Document,
        f: &mut Fonts,
        layout: &mut Typesetter,
    ) -> Result<(), String> {
        let Some(solutions) = &self.spec.solutions else {
            return Ok(());
        };
        paginate(
            self.spec,
            solutions,
            self.inline_notes(),
            layout,
            |page, pieces| {
                let physical = self.answers[0].page + page + 1;
                let settings = PageSettings::from_wh(595.28, 841.89).unwrap();
                let label = self.body_label(physical - 1);
                let mut p = doc.start_page_with(settings);
                let mut s = p.surface();
                f.page_number(&mut s, &label);
                let mut links = vec![];
                if self.has_contents() {
                    links.push(contents_link());
                }
                if pieces.iter().any(|p| p.x > 0.) {
                    color(&mut s, RULE);
                    rect(&mut s, LEFT + W / 2., TOP_Y, 0.5, END_Y - TOP_Y);
                }
                for piece in pieces {
                    let r = piece.scale;
                    let back = self.targets[piece.index];
                    s.push_transform(&Transform::from_row(r, 0., 0., r, LEFT + piece.x, piece.y));
                    let baseline = piece.baseline();
                    color(&mut s, INK);
                    f.number(&mut s, piece.index + 1, baseline, self.numbering());
                    links.push(link(
                        LEFT + piece.x,
                        piece.y + (baseline - 12.) * r,
                        INDENT * r,
                        16. * r,
                        back.page,
                        back.y,
                    ));
                    s.push_transform(&Transform::from_translate(INDENT, SOLUTION_TOP - BODY_TOP));
                    let draw_res = (|| -> Result<(), String> {
                        let has_answer = !piece.answer.is_empty();
                        let mut cursor = 0.;
                        let mut drew_prev = false;
                        if has_answer {
                            let dy = paint_body(&mut s, f, &piece.answer)?;
                            cursor = dy - BODY_TOP;
                            drew_prev = true;
                        }
                        if let Some(line) = piece.explanation.first() {
                            color(&mut s, INK);
                            let y = BODY_TOP + line.up.max(9.);
                            let offset = if !has_answer {
                                f.caption(&mut s, "续", (-INDENT + 14., y + 13.), 8., 16.);
                                0.
                            } else {
                                let offset = cursor + EXPLANATION_GAP;
                                f.heading(&mut s, "解析", (-INDENT + 5., offset + y), 9., 18.);
                                offset
                            };
                            s.push_transform(&Transform::from_translate(0., offset));
                            let res = paint_body(&mut s, f, &piece.explanation);
                            s.pop();
                            cursor = offset + res? - BODY_TOP;
                            drew_prev = true;
                        }
                        if let Some(line) = piece.note.first() {
                            let y = BODY_TOP + line.up.max(9.);
                            let offset = if drew_prev {
                                let offset = cursor + NOTE_GAP;
                                color(&mut s, RULE);
                                rect(
                                    &mut s,
                                    0.,
                                    BODY_TOP + cursor + NOTE_GAP * 0.45,
                                    W - INDENT,
                                    0.45,
                                );
                                color(&mut s, INK);
                                f.heading(&mut s, "笔记", (-INDENT + 5., offset + y), 9., 18.);
                                offset
                            } else {
                                color(&mut s, INK);
                                if piece.note_continued {
                                    f.caption(&mut s, "续", (-INDENT + 14., y + 13.), 8., 16.);
                                } else {
                                    f.heading(&mut s, "笔记", (-INDENT + 5., y + 13.), 9., 18.);
                                }
                                0.
                            };
                            s.push_transform(&Transform::from_translate(0., offset));
                            let res = paint_body(&mut s, f, &piece.note);
                            s.pop();
                            res?;
                        }
                        Ok(())
                    })();
                    s.pop();
                    s.pop();
                    draw_res.map_err(|e| format!("solution {}: {e}", piece.index + 1))?;
                }
                drop(s);
                for a in links {
                    p.add_annotation(a);
                }
                Ok(())
            },
        )
    }

    pub(in crate::render) fn notes_appendix(
        &self,
        doc: &mut Document,
        f: &mut Fonts,
        layout: &mut Typesetter,
    ) -> Result<(), String> {
        let Some(first_page) = self.notes_first_page else {
            return Ok(());
        };
        paginate_notes(self.spec, layout, |page, pieces| {
            let physical = first_page + page + 1;
            let settings = PageSettings::from_wh(595.28, 841.89).unwrap();
            let label = self.body_label(physical - 1);
            let mut p = doc.start_page_with(settings);
            let mut s = p.surface();
            f.page_number(&mut s, &label);
            let mut links = vec![];
            if self.has_contents() {
                links.push(contents_link());
            }
            for piece in pieces {
                let r = piece.scale;
                let back = self.targets[piece.index];
                s.push_transform(&Transform::from_row(r, 0., 0., r, LEFT + piece.x, piece.y));
                let baseline = piece.baseline();
                color(&mut s, INK);
                f.number(&mut s, piece.index + 1, baseline, self.numbering());
                links.push(link(
                    LEFT + piece.x,
                    piece.y + (baseline - 12.) * r,
                    INDENT * r,
                    16. * r,
                    back.page,
                    back.y,
                ));
                s.push_transform(&Transform::from_translate(INDENT, SOLUTION_TOP - BODY_TOP));
                let draw_res = (|| -> Result<(), String> {
                    if let Some(line) = piece.note.first()
                        && piece.note_continued
                    {
                        color(&mut s, INK);
                        let y = BODY_TOP + line.up.max(9.);
                        f.caption(&mut s, "续", (-INDENT + 14., y + 13.), 8., 16.);
                    }
                    paint_body(&mut s, f, &piece.note)?;
                    Ok(())
                })();
                s.pop();
                s.pop();
                draw_res.map_err(|e| format!("note {}: {e}", piece.index + 1))?;
            }
            drop(s);
            for a in links {
                p.add_annotation(a);
            }
            Ok(())
        })
    }
}
