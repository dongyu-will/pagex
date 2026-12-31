use base64::Engine as _;
use serde_json::Value;

const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;

pub struct Question {
    pub tag: String,
    pub parts: Vec<Part>,
}
#[derive(PartialEq, Eq, Hash)]
pub enum Part {
    Text(String),
    Option(String),
    Inline(String),
    Block(String),
    Figure(Figure),
    Image(ImagePart),
}
pub struct ImagePart {
    pub data: std::sync::Arc<Vec<u8>>,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
}
impl PartialEq for ImagePart {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
            && self.max_width.map(f32::to_bits) == other.max_width.map(f32::to_bits)
            && self.max_height.map(f32::to_bits) == other.max_height.map(f32::to_bits)
    }
}
impl Eq for ImagePart {}
impl std::hash::Hash for ImagePart {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.data.len().hash(state);
        self.data.hash(state);
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawImagePart {
    data: String,
    max_width: Option<f32>,
    max_height: Option<f32>,
}
type Labels = Vec<(f32, f32, f32, String)>;
type Asset = (String, f32, f32, f32, Labels);
#[derive(PartialEq)]
pub struct Figure {
    pub key: String,
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub labels: Labels,
}

// The parser rejects non-finite coordinates. Equality also checks dimensions and labels.
impl Eq for Figure {}
impl std::hash::Hash for Figure {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

fn positive(x: f32) -> bool {
    x > 0. && x <= 100_000.
}
fn part((kind, v): (String, Value)) -> Option<Part> {
    if kind == "asset" {
        let (key, scale, width, height, labels): Asset = serde_json::from_value(v).ok()?;
        if ![scale, width, height].into_iter().all(positive)
            || labels
                .iter()
                .any(|(x, y, z, _)| !x.is_finite() || !y.is_finite() || !positive(*z))
        {
            return None;
        }
        return Some(Part::Figure(Figure {
            key,
            scale,
            width,
            height,
            labels,
        }));
    }
    if kind == "image" {
        let raw: RawImagePart = serde_json::from_value(v).ok()?;
        let data = base64::engine::general_purpose::STANDARD
            .decode(raw.data.trim())
            .ok()?;
        if data.is_empty()
            || data.len() > MAX_IMAGE_BYTES
            || raw.max_width.is_some_and(|w| !positive(w))
            || raw.max_height.is_some_and(|h| !positive(h))
        {
            return None;
        }
        return Some(Part::Image(ImagePart {
            data: std::sync::Arc::new(data),
            max_width: raw.max_width,
            max_height: raw.max_height,
        }));
    }
    let Value::String(s) = v else { return None };
    Some(match kind.as_str() {
        "text" => Part::Text(s),
        "opt" => Part::Option(s),
        "inline" => Part::Inline(s),
        "block" => Part::Block(s),
        _ => return None,
    })
}
type Rows = Vec<Vec<(String, Value)>>;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub start: usize,
    pub path: Vec<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solution {
    #[serde(deserialize_with = "solution_parts")]
    pub answer: Vec<Part>,
    #[serde(default, deserialize_with = "solution_parts")]
    pub explanation: Vec<Part>,
}

fn solution_parts<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Part>, D::Error> {
    use serde::{Deserialize, de::Error};
    let raw = Vec::<(String, Value)>::deserialize(d)?;
    if raw.is_empty() {
        return Err(D::Error::custom("empty solution"));
    }
    raw.into_iter()
        .map(|entry| part(entry).ok_or_else(|| D::Error::custom("invalid solution part")))
        .collect()
}

type NoteParts = Option<Vec<Part>>;

fn deserialize_notes<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<NoteParts>>, D::Error> {
    use serde::{Deserialize, de::Error};
    let raw = Option::<Vec<Option<Vec<(String, Value)>>>>::deserialize(d)?;
    let Some(items) = raw else { return Ok(None) };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(entries) = item else {
            out.push(None);
            continue;
        };
        if entries.is_empty() {
            return Err(D::Error::custom("empty note"));
        }
        let parts = entries
            .into_iter()
            .map(|entry| part(entry).ok_or_else(|| D::Error::custom("invalid note part")))
            .collect::<Result<Vec<_>, _>>()?;
        out.push(Some(parts));
    }
    Ok(Some(out))
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterNumbering {
    #[default]
    Chinese,
    Arabic,
    Decimal,
    None,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Standard,
    Spacious,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contents {
    #[default]
    Compact,
    BySubject,
    None,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterHeadings {
    #[default]
    All,
    First,
    None,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionNumbering {
    #[default]
    Dot,
    Parentheses,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(try_from = "u8")]
pub enum AnswerColumns {
    One,
    #[default]
    Two,
}

impl TryFrom<u8> for AnswerColumns {
    type Error = &'static str;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::One),
            2 => Ok(Self::Two),
            _ => Err("answer_columns must be 1 or 2"),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edition {
    #[serde(default)]
    pub density: Density,
    #[serde(default)]
    pub contents: Contents,
    #[serde(default)]
    pub chapter_headings: ChapterHeadings,
    #[serde(default)]
    pub question_numbering: QuestionNumbering,
    #[serde(default)]
    pub answer_columns: AnswerColumns,
    #[serde(default)]
    pub chapter_numbering: ChapterNumbering,
    pub solutions: Option<Vec<Solution>>,
    #[serde(default, deserialize_with = "deserialize_notes")]
    pub notes: Option<Vec<NoteParts>>,
    #[serde(default = "default_title")]
    pub title: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sections: Vec<Section>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    #[serde(alias = "items")]
    questions: Rows,
    document: Edition,
}

fn default_title() -> String {
    "练习册".into()
}

pub fn request(bytes: &[u8]) -> Result<(Vec<Question>, Option<Edition>), String> {
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return parse(bytes).map(|rows| (rows, None));
    }
    let Book {
        questions,
        document,
    } = serde_json::from_slice(bytes).map_err(|_| "invalid document or questions")?;
    let valid = |s: &str| s.chars().count() <= 128 && !s.chars().any(char::is_control);
    if document.title.trim().is_empty() || !valid(&document.title) {
        return Err("invalid document text".into());
    }
    for optional in [&document.author, &document.description] {
        if let Some(s) = optional
            && (s.trim().is_empty() || !valid(s))
        {
            return Err("invalid document text".into());
        }
    }
    if let Some(solutions) = &document.solutions {
        if solutions.len() != questions.len() {
            return Err("expected one solution per question".into());
        }
        if solutions
            .windows(2)
            .any(|pair| pair[0].explanation.is_empty() != pair[1].explanation.is_empty())
        {
            return Err("provide explanations for all questions or none".into());
        }
    }
    if let Some(notes) = &document.notes
        && notes.len() != questions.len()
    {
        return Err("expected one note per question".into());
    }
    let mut last = 0;
    for section in &document.sections {
        if (last == 0 && section.start != 1)
            || section.start <= last
            || section.start > questions.len()
            || !(2..=12).contains(&section.path.len())
            || section
                .path
                .iter()
                .any(|s| !valid(s) || s.trim().is_empty())
        {
            return Err(format!("invalid section at question {}", section.start));
        }
        last = section.start;
    }
    Ok((decode(questions)?, Some(document)))
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Question>, String> {
    decode(serde_json::from_slice(bytes).map_err(|_| "invalid book JSON")?)
}

fn decode(rows: Rows) -> Result<Vec<Question>, String> {
    if rows.is_empty() {
        return Err("empty book".into());
    }
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| {
            let mut it = row.into_iter();
            let invalid = || format!("invalid question at position {}", i + 1);
            let Some((kind, Value::String(tag))) = it.next() else {
                return Err(invalid());
            };
            if kind != "tag"
                || tag.trim().is_empty()
                || tag.chars().any(char::is_control)
                || it.len() == 0
            {
                return Err(invalid());
            }
            let parts = it.map(part).collect::<Option<_>>().ok_or_else(invalid)?;
            Ok(Question { tag, parts })
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_partial_books() {
        for bad in [
            "[]",
            "[[]]",
            r#"[[["tag","Q1"]]]"#,
            r#"[[["tag","Q1"],["text","ok"]],[["tag","Q2"],["unknown","foo"]]]"#,
            r#"[[["tag","Q1"],["asset",["hello",0,3,4,[]]]]]"#,
            r#"[[["tag","Q1\nQ2"],["text","ok"]]]"#,
        ] {
            assert!(parse(bad.as_bytes()).is_err())
        }
    }
    #[test]
    fn validates_image_parts_and_notes() {
        let valid = r#"{"document":{"title":"t","notes":[null,[["text","笔记"],["image",{"data":"AQID","max_width":120}]]]},"questions":[[["tag","1"],["text","a"]],[["tag","2"],["text","b"]]]}"#;
        let (rows, ed) = request(valid.as_bytes()).unwrap();
        assert_eq!(rows.len(), 2);
        let notes = ed.unwrap().notes.unwrap();
        assert!(notes[0].is_none());
        assert_eq!(notes[1].as_ref().unwrap().len(), 2);
        for bad in [
            r#"{"document":{"notes":[[]]},"questions":[[["tag","1"],["text","a"]]]}"#,
            r#"{"document":{"notes":[null,null]},"questions":[[["tag","1"],["text","a"]]]}"#,
            r#"{"document":{"notes":[[["image",{"data":""}]]]},"questions":[[["tag","1"],["text","a"]]]}"#,
            r#"{"document":{"notes":[[["image",{"data":"AQID","max_height":0}]]]},"questions":[[["tag","1"],["text","a"]]]}"#,
            r#"{"document":{"notes":[[["image",{"data":"!!!"}]]]},"questions":[[["tag","1"],["text","a"]]]}"#,
        ] {
            assert!(request(bad.as_bytes()).is_err(), "accepted {bad}");
        }
    }
    #[test]
    fn supports_items_alias_and_optional_metadata() {
        let with_items = r#"{"document":{"author":"Alice","description":"Handout"},"items":[[["tag","1"],["text","hello"]]]}"#;
        let (rows, ed) = request(with_items.as_bytes()).unwrap();
        let ed = ed.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(ed.title, "练习册");
        assert_eq!(ed.author.as_deref(), Some("Alice"));
        assert_eq!(ed.description.as_deref(), Some("Handout"));

        let omitted = r#"{"document":{},"questions":[[["tag","1"],["text","hello"]]]}"#;
        let (_, ed) = request(omitted.as_bytes()).unwrap();
        let ed = ed.unwrap();
        assert_eq!(ed.title, "练习册");
        assert!(ed.author.is_none());
        assert!(ed.description.is_none());

        let too_long = "a".repeat(129);
        for bad in [
            r#"{"document":{},"questions":[[["tag","1"],["text","a"]]],"items":[[["tag","1"],["text","a"]]]}"#.to_string(),
            r#"{"document":{},"items":[[["tag","1"],["text","a"]]],"questions":null}"#.to_string(),
            r#"{"document":{},"questions":[[["tag","1"],["text","a"]]],"items":null}"#.to_string(),
            r#"{"document":{},"items":null}"#.to_string(),
            r#"{"document":{}}"#.to_string(),
            r#"{"document":{"author":"  "},"items":[[["tag","1"],["text","a"]]]}"#.to_string(),
            r#"{"document":{"description":"\n"},"items":[[["tag","1"],["text","a"]]]}"#.to_string(),
            format!(r#"{{"document":{{"author":"{too_long}"}},"items":[[["tag","1"],["text","a"]]]}}"#),
            format!(r#"{{"document":{{"description":"{too_long}"}},"items":[[["tag","1"],["text","a"]]]}}"#),
            r#"{"document":{"author":true},"items":[[["tag","1"],["text","a"]]]}"#.to_string(),
        ] {
            assert!(request(bad.as_bytes()).is_err(), "accepted {bad}");
        }
    }
}
