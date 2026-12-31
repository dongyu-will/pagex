//! Request-local formula layout cache and vector drawing.
use super::{Fonts, INK, color, rect};
use krilla::{
    color::luma,
    geom::{PathBuilder, Point},
    paint::{Stroke, StrokeDash},
    surface::Surface,
};
use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_types::{DisplayItem as I, DisplayList as DL, MathStyle, PathCommand as P};
use std::{collections::HashMap, sync::Arc};

// Keys borrow only this request. Retain small, path-free display lists to bound memory.
#[derive(Default)]
pub(super) struct Formulas<'a> {
    lists: HashMap<(&'a str, bool), Arc<DL>>,
}

impl<'a> Formulas<'a> {
    pub(super) fn get(&mut self, tex: &'a str, block: bool) -> Result<Arc<DL>, String> {
        if tex.len() > 64 {
            return formula(tex, block).map(Arc::new);
        }
        if self.lists.len() >= 4096 {
            self.lists.clear();
        }
        let entry = match self.lists.entry((tex, block)) {
            std::collections::hash_map::Entry::Occupied(hit) => return Ok(Arc::clone(hit.get())),
            std::collections::hash_map::Entry::Vacant(slot) => slot,
        };
        let list = Arc::new(formula(tex, block)?);
        if list.items.len() <= 16 && !list.items.iter().any(|x| matches!(x, I::Path { .. })) {
            entry.insert(Arc::clone(&list));
        }
        Ok(list)
    }
}

fn formula(t: &str, block: bool) -> Result<DL, String> {
    let ast = ratex_parser::parse(t).map_err(|_| "formula parse failure")?;
    let root = layout(
        &ast,
        &LayoutOptions {
            style: if block {
                MathStyle::Display
            } else {
                MathStyle::Text
            },
            ..Default::default()
        },
    );
    validate_layout(&root).map_err(|_| "invalid math layout")?;
    Ok(to_display_list(&root))
}
pub(super) fn math(
    s: &mut Surface,
    f: &mut Fonts,
    d: &DL,
    left: f32,
    top: f32,
    z: f32,
) -> Result<(), String> {
    let u = |v: f64| v as f32 * z;
    for item in &d.items {
        let (x, y, col) = match item {
            I::GlyphPath { x, y, color, .. }
            | I::Line { x, y, color, .. }
            | I::Rect { x, y, color, .. }
            | I::Path { x, y, color, .. } => (left + u(*x), top + u(*y), color),
        };
        if col.a == 0.0 {
            continue;
        }
        let lightness = if col.r == 1. && col.g == 1. && col.b == 1. {
            255
        } else {
            INK
        };
        color(s, lightness);
        match item {
            I::GlyphPath {
                font,
                char_code,
                scale,
                ..
            } => {
                let ch = char::from_u32(*char_code)
                    .ok_or_else(|| "invalid character code in formula".to_string())?;
                let (face, glyph) = f.glyph(font, ch)?;
                s.draw_glyphs(
                    Point::from_xy(x, y),
                    std::slice::from_ref(glyph),
                    face.clone(),
                    ch.encode_utf8(&mut [0; 4]),
                    u(*scale),
                    false,
                );
            }
            I::Line {
                width,
                thickness,
                dashed,
                ..
            } => {
                let (w, t) = (u(*width), u(*thickness));
                if *dashed {
                    if w > 0. && t > 0. {
                        let mut b = PathBuilder::new();
                        b.move_to(x, y);
                        b.line_to(x + w, y);
                        if let Some(path) = b.finish() {
                            s.set_fill(None);
                            s.set_stroke(Some(Stroke {
                                paint: luma::Color::new(lightness).into(),
                                width: t,
                                dash: Some(StrokeDash {
                                    array: vec![(t * 3.).max(2.), (t * 2.).max(1.5)],
                                    offset: 0.,
                                }),
                                ..Default::default()
                            }));
                            s.draw_path(&path);
                            s.set_stroke(None);
                        }
                    }
                } else {
                    rect(s, x, y - t / 2., w, t);
                }
            }
            I::Rect { width, height, .. } => rect(s, x, y, u(*width), u(*height)),
            I::Path {
                commands,
                fill: solid,
                ..
            } => {
                let mut b = PathBuilder::new();
                for c in commands.iter().copied() {
                    match c {
                        P::MoveTo { x: a, y: h } => b.move_to(x + u(a), y + u(h)),
                        P::LineTo { x: a, y: h } => b.line_to(x + u(a), y + u(h)),
                        P::CubicTo {
                            x1,
                            y1,
                            x2,
                            y2,
                            x: a,
                            y: h,
                        } => b.cubic_to(
                            x + u(x1),
                            y + u(y1),
                            x + u(x2),
                            y + u(y2),
                            x + u(a),
                            y + u(h),
                        ),
                        P::QuadTo { x1, y1, x: a, y: h } => {
                            b.quad_to(x + u(x1), y + u(y1), x + u(a), y + u(h))
                        }
                        P::Close => b.close(),
                    }
                }
                if !solid {
                    s.set_fill(None);
                    s.set_stroke(Some(Stroke {
                        paint: luma::Color::new(lightness).into(),
                        width: z * 0.0375,
                        ..Default::default()
                    }))
                }
                if let Some(path) = b.finish() {
                    s.draw_path(&path);
                }
                if !solid {
                    s.set_stroke(None)
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_share_validated_lists_only_within_one_request_and_style() {
        let mut cache = Formulas::default();
        let inline = cache.get("x^2", false).unwrap();
        assert!(Arc::ptr_eq(&inline, &cache.get("x^2", false).unwrap()));
        assert!(!Arc::ptr_eq(&inline, &cache.get("x^2", true).unwrap()));
        assert!(!Arc::ptr_eq(
            &inline,
            &Formulas::default().get("x^2", false).unwrap()
        ));
        for _ in 0..2 {
            assert!(cache.get(r"\left(x", false).is_err());
        }
        assert_eq!(cache.lists.len(), 2);
    }
}
