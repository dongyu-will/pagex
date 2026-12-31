//! Document navigation uses question positions, never display tags or cached form IDs.
use super::*;
use crate::input::{ChapterHeadings, ChapterNumbering, Contents};
use krilla::{
    annotation::{Annotation, LinkAnnotation, Target},
    destination::{Destination, XyzDestination},
    metadata::Metadata,
    outline::{Outline, OutlineNode},
};

mod study;
pub(super) const BAND: f32 = 36.;
const ROW: f32 = 25.;
const GROUP: f32 = 39.;
const TOP: f32 = 93.;
const BOTTOM: f32 = 792.;

fn chinese_number(n: usize) -> String {
    const DIGITS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    if n < 10 {
        return DIGITS[n].to_string();
    }
    let (place, unit) = match n {
        10..=99 => (10, '十'),
        100..=999 => (100, '百'),
        1000..=9999 => (1000, '千'),
        _ => (10000, '万'),
    };
    let mut text = if n < 20 {
        String::new()
    } else {
        chinese_number(n / place)
    };
    text.push(unit);
    let rest = n % place;
    if rest != 0 {
        if rest < place / 10 {
            text.push('零');
        }
        if (10..20).contains(&rest) {
            text.push('一');
        }
        text.push_str(&chinese_number(rest));
    }
    text
}

impl ChapterNumbering {
    fn label(self, subject: usize, chapter: usize) -> String {
        match self {
            Self::Chinese => format!("第{}章", chinese_number(chapter)),
            Self::Arabic => format!("第{chapter}章"),
            Self::Decimal => format!("{subject:02}.{chapter:02}"),
            Self::None => String::new(),
        }
    }
}

#[derive(Default)]
struct Node<'a> {
    name: &'a str,
    number: String,
    starts: Vec<usize>,
    children: Vec<Node<'a>>,
    by_name: HashMap<&'a str, usize>,
}
impl<'a> Node<'a> {
    fn child(&mut self, name: &'a str) -> usize {
        *self.by_name.entry(name).or_insert_with(|| {
            self.children.push(Node {
                name,
                ..Default::default()
            });
            self.children.len() - 1
        })
    }
    fn title(&self) -> String {
        if self.number.is_empty() {
            self.name.to_owned()
        } else {
            format!("{} {}", self.number, self.name)
        }
    }
    fn bookmark(&self, targets: &[Anchor]) -> OutlineNode {
        let mut node = OutlineNode::new(self.title(), targets[self.starts[0]].destination());
        if self.starts.len() > 1 {
            for &pos in &self.starts {
                node.push_child(OutlineNode::new(
                    format!("第 {} 题起", pos + 1),
                    targets[pos].destination(),
                ));
            }
        }
        for child in &self.children {
            node.push_child(child.bookmark(targets));
        }
        node
    }
}
#[derive(Clone, Copy, Default)]
struct Anchor {
    x: f32,
    page: usize,
    y: f32,
}
impl Anchor {
    fn destination(&self) -> XyzDestination {
        XyzDestination::new(self.page, Point::from_xy(self.x, self.y))
    }
}
pub(super) fn contents_link() -> Annotation {
    link(LEFT + W / 2. - 26., 808., 52., 23., 0, 0.)
}

fn link(x: f32, y: f32, w: f32, h: f32, page: usize, top: f32) -> Annotation {
    Anchor {
        page,
        x: 0.,
        y: top,
    }
    .annotation(x, y, w, h)
}
impl Anchor {
    fn annotation(&self, x: f32, y: f32, w: f32, h: f32) -> Annotation {
        let dest = self.destination();
        Annotation::new_link(
            LinkAnnotation::new(
                Rect::from_xywh(x, y, w, h).unwrap(),
                Target::Destination(Destination::Xyz(dest)),
            ),
            None,
        )
    }
}
struct Row {
    subject: usize,
    chapter: usize,
    heading: bool,
    y: f32,
}
#[derive(Clone, Copy, Default)]
struct Position {
    subject: usize,
    chapter: usize,
    segment: usize,
}
pub(super) struct Book<'a> {
    spec: &'a Edition,
    tree: Node<'a>,
    positions: Vec<Position>,
    contents: Vec<Vec<Row>>,
    targets: Vec<Anchor>,
    answers: Vec<Anchor>,
    notes_anchors: HashMap<usize, Anchor>,
    notes_first_page: Option<usize>,
}
impl<'a> Book<'a> {
    pub(super) fn new(spec: &'a Edition, count: usize, fonts: &Fonts) -> Result<Self, String> {
        if spec
            .sections
            .iter()
            .flat_map(|s| s.path.iter().take(2))
            .any(|s| !fonts.supports(s))
        {
            return Err("unsupported glyph in heading".into());
        }
        let mut tree = Node::default();
        let mut positions = vec![Position::default(); count];
        let mut previous: &[String] = &[];
        for (i, section) in spec.sections.iter().enumerate() {
            let start = section.start - 1;
            let end = spec.sections.get(i + 1).map_or(count, |s| s.start - 1);
            let common = previous
                .iter()
                .zip(&section.path)
                .take_while(|(a, b)| a == b)
                .count();
            let mut node = &mut tree;
            let mut pos = Position::default();
            for (level, name) in section.path.iter().enumerate() {
                let id = node.child(name);
                node = &mut node.children[id];
                if level >= common {
                    node.starts.push(start);
                }
                if level == 0 {
                    pos.subject = id;
                }
                if level == 1 {
                    pos.chapter = id;
                    pos.segment = node.starts.len();
                }
            }
            positions[start..end].fill(pos);
            previous = &section.path;
        }
        let mut contents = Vec::new();
        let mut sheet = Vec::new();
        let mut y = TOP;
        for (subject, group) in tree.children.iter_mut().enumerate() {
            for (chapter, node) in group.children.iter_mut().enumerate() {
                node.number = spec.chapter_numbering.label(subject + 1, chapter + 1);
                if matches!(spec.contents, Contents::None) {
                    continue;
                }
                let new_subject = chapter == 0
                    && matches!(spec.contents, Contents::BySubject)
                    && !sheet.is_empty();
                let need = ROW + if chapter == 0 { GROUP } else { 0. };
                if new_subject || y + need > BOTTOM {
                    contents.push(std::mem::take(&mut sheet));
                    y = TOP;
                }
                let heading = chapter == 0 || sheet.is_empty();
                if heading {
                    y += GROUP;
                }
                sheet.push(Row {
                    subject,
                    chapter,
                    heading,
                    y,
                });
                y += ROW;
            }
        }
        if !sheet.is_empty() {
            contents.push(sheet);
        }
        Ok(Self {
            spec,
            tree,
            positions,
            contents,
            targets: vec![],
            answers: vec![],
            notes_anchors: HashMap::new(),
            notes_first_page: None,
        })
    }
    pub(super) fn has_notes(&self) -> bool {
        self.spec
            .notes
            .as_ref()
            .is_some_and(|n| n.iter().any(Option::is_some))
    }
    pub(super) fn inline_notes(&self) -> bool {
        self.has_notes()
            && self.spec.solutions.as_ref().is_some_and(|s| {
                !s[0].explanation.is_empty()
                    || matches!(self.spec.answer_columns, AnswerColumns::One)
            })
    }
    pub(super) fn separate_notes(&self) -> bool {
        self.has_notes() && !self.inline_notes()
    }
    pub(super) fn space(&self) -> Option<f32> {
        match self.spec.density {
            Density::Compact => Some(6.),
            Density::Standard => None,
            Density::Spacious => Some(25. * 72. / 25.4),
        }
    }
    fn body_label(&self, index: usize) -> String {
        format!("{:03}", index + 1)
    }
    pub(super) fn has_contents(&self) -> bool {
        !self.contents.is_empty()
    }
    fn has_sections(&self) -> bool {
        !self.tree.children.is_empty()
    }
    pub(super) fn numbering(&self) -> QuestionNumbering {
        self.spec.question_numbering
    }
    pub(super) fn starts_chapter(&self, i: usize) -> bool {
        let pos = self.positions[i];
        self.has_sections()
            && match self.spec.chapter_headings {
                ChapterHeadings::None => false,
                ChapterHeadings::First => {
                    self.tree.children[pos.subject].children[pos.chapter].starts[0] == i
                }
                ChapterHeadings::All => {
                    i == 0
                        || self.positions[i].subject != self.positions[i - 1].subject
                        || self.positions[i].chapter != self.positions[i - 1].chapter
                }
            }
    }
    pub(super) fn question_page_label(&self, n: usize) -> String {
        self.body_label(n + self.contents.len() - 1)
    }
    pub(super) fn heading(&self, s: &mut Surface, f: &Fonts, i: usize, y: f32) {
        let pos = self.positions[i];
        let chapter = &self.tree.children[pos.subject].children[pos.chapter];
        color(s, INK);
        let offset = if chapter.number.is_empty() {
            0.
        } else {
            f.heading(s, &chapter.number, (LEFT, y + 17.), 9., INDENT - 5.);
            INDENT
        };
        f.heading(
            s,
            chapter.name,
            (LEFT + offset, y + 18.),
            15.,
            401. - offset,
        );
        rect(s, LEFT, y + 26., W, 0.55);
        if matches!(self.spec.chapter_headings, ChapterHeadings::All) && chapter.starts.len() > 1 {
            f.caption(
                s,
                &format!("第 {} / {} 段", pos.segment, chapter.starts.len()),
                (472., y + 18.),
                9.,
                74.,
            );
        }
    }

    pub(super) fn front(
        &mut self,
        doc: &mut Document,
        f: &mut Fonts,
        layout: &mut Typesetter,
        rows: &[Question],
    ) -> Result<(), String> {
        let mut meta = Metadata::new()
            .title(self.spec.title.clone())
            .language("zh-CN".into())
            .creator("pagex".into());
        if let Some(author) = &self.spec.author {
            meta = meta.authors(vec![author.clone()]);
        }
        if let Some(description) = &self.spec.description {
            meta = meta.description(description.clone());
        }
        doc.set_metadata(meta);
        if !self.has_sections() && self.spec.solutions.is_none() && !self.has_notes() {
            return Ok(());
        }
        // Run the same two-page balancer before writing forward links. No PDF
        // painting here; precompiled questions only need their stored dimensions.
        let mut targets = vec![Anchor::default(); rows.len()];
        let mut measure = Pages::new(Some(self), |qs, n| {
            let mut y = 42.6;
            let spacing = gap(qs);
            for q in qs {
                targets[q.index] = Anchor {
                    x: 0.,
                    page: self.contents.len() + n - 1,
                    y: y - 6.,
                };
                if q.heading {
                    y += BAND;
                }
                y += height(&q.body) * q.scale() + spacing + q.space.unwrap_or_default();
            }
            Ok(())
        });
        let mut formulas = Formulas::default();
        for (i, chunk) in rows.chunks(BATCH).enumerate() {
            measure.push(prepare(layout, chunk, i, &mut formulas)?)?;
        }
        measure.finish()?;
        let mut outline = Outline::new();
        if self.has_contents() {
            outline.push_child(OutlineNode::new(
                "目录".into(),
                XyzDestination::new(0, Point::from_xy(0., 0.)),
            ));
        }
        for group in &self.tree.children {
            outline.push_child(group.bookmark(&targets));
        }
        let mut next_page = targets.last().unwrap().page + 1;
        if let Some(solutions) = &self.spec.solutions {
            let (answers, count) = study::measure(solutions, layout, next_page, self)?;
            self.answers = answers;
            next_page += count;
            let mut root =
                OutlineNode::new(self.appendix_title().into(), self.answers[0].destination());
            for group in &self.tree.children {
                let mut subject = OutlineNode::new(
                    group.name.into(),
                    self.answers[group.starts[0]].destination(),
                );
                for chapter in &group.children {
                    subject.push_child(OutlineNode::new(
                        chapter.title(),
                        self.answers[chapter.starts[0]].destination(),
                    ));
                }
                root.push_child(subject);
            }
            outline.push_child(root);
        }
        if self.separate_notes() {
            let (notes_anchors, first_note) =
                study::measure_notes(self.spec, layout, next_page, self)?;
            self.notes_anchors = notes_anchors;
            self.notes_first_page = first_note;
            if let Some(first) = self.notes_first_page {
                let mut root = OutlineNode::new(
                    "个人笔记".into(),
                    XyzDestination::new(first, Point::from_xy(0., 0.)),
                );
                for (subj_id, group) in self.tree.children.iter().enumerate() {
                    let mut chap_nodes = Vec::new();
                    let mut first_subj_anchor = None;
                    for (chap_id, chapter) in group.children.iter().enumerate() {
                        if let Some(first_q) = (0..rows.len()).find(|&idx| {
                            self.positions[idx].subject == subj_id
                                && self.positions[idx].chapter == chap_id
                                && self.notes_anchors.contains_key(&idx)
                        }) {
                            let anchor = self.notes_anchors[&first_q];
                            if first_subj_anchor.is_none() {
                                first_subj_anchor = Some(anchor);
                            }
                            chap_nodes
                                .push(OutlineNode::new(chapter.title(), anchor.destination()));
                        }
                    }
                    if let Some(subj_anchor) = first_subj_anchor {
                        let mut subject =
                            OutlineNode::new(group.name.into(), subj_anchor.destination());
                        for child in chap_nodes {
                            subject.push_child(child);
                        }
                        root.push_child(subject);
                    }
                }
                outline.push_child(root);
            }
        }
        doc.set_outline(outline);
        for (i, sheet) in self.contents.iter().enumerate() {
            let physical = i + 1;
            let settings = PageSettings::from_wh(595.28, 841.89).unwrap();
            let label = format!("{physical:03}");
            let mut p = doc.start_page_with(settings);
            let mut s = p.surface();
            f.page_number(&mut s, &label);
            color(&mut s, INK);
            f.heading(&mut s, "目录", (LEFT, 76.), 23., 120.);
            let mut links = vec![];
            if let Some(first) = self.answers.first() {
                f.heading(
                    &mut s,
                    self.appendix_title(),
                    (LEFT + W - 127., 74.),
                    11.,
                    82.,
                );
                f.caption(
                    &mut s,
                    &self.body_label(first.page),
                    (LEFT + W - 32., 74.),
                    11.,
                    32.,
                );
                links.push(first.annotation(LEFT + W - 132., 54., 132., 27.));
            }
            if let Some(first) = self.notes_first_page {
                let (tx, px, lx, lw) = if self.answers.is_empty() {
                    (LEFT + W - 127., LEFT + W - 32., LEFT + W - 132., 132.)
                } else {
                    (LEFT + W - 245., LEFT + W - 170., LEFT + W - 250., 112.)
                };
                f.heading(&mut s, "个人笔记", (tx, 74.), 11., 82.);
                f.caption(&mut s, &self.body_label(first), (px, 74.), 11., 32.);
                links.push(link(lx, 54., lw, 27., first, 0.));
            }
            for row in sheet {
                let group = &self.tree.children[row.subject];
                let chapter = &group.children[row.chapter];
                let y = row.y;
                if row.heading {
                    color(&mut s, INK);
                    f.heading(&mut s, group.name, (LEFT, y - 13.), 14., W);
                    color(&mut s, RULE);
                    rect(&mut s, LEFT, y - 5., W, 0.6);
                }
                let dest = targets[chapter.starts[0]];
                let offset = if matches!(self.spec.contents, Contents::BySubject)
                    && !chapter.number.is_empty()
                {
                    color(&mut s, INK);
                    f.caption(&mut s, &chapter.number, (LEFT, y + 16.), 10., 40.);
                    48.
                } else {
                    0.
                };
                color(&mut s, INK);
                f.caption(
                    &mut s,
                    chapter.name,
                    (LEFT + offset, y + 16.),
                    11.,
                    W - 48. - offset,
                );
                f.caption(
                    &mut s,
                    &self.body_label(dest.page),
                    (LEFT + W - 32., y + 16.),
                    11.,
                    32.,
                );
                links.push(dest.annotation(LEFT, y, W, ROW));
            }
            drop(s);
            for a in links {
                p.add_annotation(a);
            }
        }
        self.targets = targets;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chapter_numbers() {
        for (n, expected) in [
            (1, "一"),
            (10, "十"),
            (12, "十二"),
            (22, "二十二"),
            (101, "一百零一"),
            (110, "一百一十"),
            (1010, "一千零一十"),
            (10001, "一万零一"),
        ] {
            assert_eq!(chinese_number(n), expected);
        }
        let labels: std::collections::HashSet<_> = (1..=10000).map(chinese_number).collect();
        assert_eq!(labels.len(), 10000);
    }
}
