//! Precompiled, individually selectable vector forms with shared or per-document font subsets.
//! A form is only valid inside a document created by the same library.
use crate::graphics::xobject::XObject;
use crate::serialize::Cacheable;
use crate::{
    chunk_container::ChunkContainer, error::KrillaResult, serialize::SerializeContext,
    text::cid::CIDFont,
};
use crate::{geom::Rect, stream::StreamBuilder, surface::Surface, Document, SerializeSettings};
use pdf_writer::{Chunk, Ref};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::HashSet;
use std::sync::Arc;

/// A drawing compiled once. Its resource dictionary travels with the form.
#[derive(Clone)]
pub struct PreparedForm {
    pub(crate) library: Arc<()>,
    pub(crate) id: Ref,
    pub(crate) bounds: Rect,
    pub(crate) chunk: Arc<Chunk>,
    glyphs: Arc<[(Ref, u16)]>,
}

/// Collect local-coordinate text and path drawings. No pages are created here.
#[derive(Default)]
pub struct FormBuilder {
    doc: Document,
    library: Arc<()>,
    subset_fonts: bool,
}

impl FormBuilder {
    /// Record glyph usage so each exported document can embed its own subset.
    pub fn with_font_subsetting() -> Self {
        Self {
            subset_fonts: true,
            ..Self::default()
        }
    }

    /// Compile one form. External objects, images and masks must be drawn dynamically.
    pub fn record(
        &mut self,
        draw: impl FnOnce(&mut Surface<'_>),
    ) -> Result<PreparedForm, &'static str> {
        let sc = &mut self.doc.serializer_context;
        let mut chunks = crate::chunk_container::ChunkContainer::new(sc);
        sc.recording = self.subset_fonts.then(Vec::new);
        let mut builder = StreamBuilder::new(sc, &mut chunks);
        draw(&mut builder.surface());
        let stream = builder.finish();
        let mut glyphs = sc.recording.take().unwrap_or_default();
        glyphs.sort_unstable();
        glyphs.dedup();
        let rd = &stream.resource_dictionary;
        if stream.uses_mask
            || rd.x_objects.len()
                + rd.color_spaces.len()
                + rd.ext_g_states.len()
                + rd.patterns.len()
                + rd.shadings.len()
                != 0
        {
            return Err("form contains external resources");
        }
        // A tight form clip cuts off edge antialiasing and stroke caps.
        let b = stream.bbox;
        let bounds = Rect::from_ltrb(b.left() - 2., b.top() - 2., b.right() + 2., b.bottom() + 2.)
            .ok_or("invalid form bounds")?;
        let id = sc.new_ref();
        XObject::new(stream, false, false, Some(bounds)).serialize(sc, &mut chunks, id);
        let mut chunk = chunks.non_stream.resource_dictionaries;
        chunk.extend(
            &chunks
                .streams
                .x_objects
                .pop()
                .ok_or("missing form stream")?,
        );
        Ok(PreparedForm {
            library: self.library.clone(),
            id,
            bounds,
            chunk: Arc::new(chunk),
            glyphs: glyphs.into(),
        })
    }

    /// Freeze the subset once, before any request-specific labels or pages exist.
    pub fn finish(mut self) -> Result<FormLibrary, String> {
        let sc = &mut self.doc.serializer_context;
        let chunks = &mut self.doc.chunk_container;
        // Type 3 glyphs may refer to additional, document-local graphics.
        if sc.has_type3_fonts() {
            return Err("pre-render requires CID fonts".into());
        }
        let sources = self.subset_fonts.then(|| sc.form_fonts());
        sc.serialize_fonts(chunks)
            .map_err(|e| format!("cannot freeze question fonts: {e}"))?;
        let mut fonts = sc.new_chunk();
        for chunk in &chunks.streams.fonts {
            fonts.extend(chunk);
        }
        fonts.extend(&chunks.non_stream.fonts);
        Ok(FormLibrary(Arc::new(Resources {
            library: self.library,
            next: sc.cur_ref,
            sources,
            fonts,
        })))
    }
}

struct Resources {
    sources: Option<Vec<(Ref, CIDFont)>>,
    pub(crate) library: Arc<()>,
    next: Ref,
    fonts: Chunk,
}

/// Shared immutable resources. Each export has its own set of selected forms.
pub struct FormLibrary(Arc<Resources>);
impl FormLibrary {
    /// Reserve the frozen reference range. New page and label references follow it.
    pub fn document(&self, settings: SerializeSettings) -> Document {
        let mut doc = Document::new_with(settings);
        let sc = &mut doc.serializer_context;
        sc.cur_ref = self.0.next;
        sc.forms = Some(Selection {
            resources: self.0.clone(),
            forms: HashSet::new(),
            codes: FxHashMap::default(),
        });
        doc
    }
}

// Only the current export owns this set. Form bytes and source fonts stay immutable.
pub(crate) struct Selection {
    resources: Arc<Resources>,
    forms: HashSet<Ref>,
    codes: FxHashMap<Ref, FxHashSet<u16>>,
}

impl Selection {
    pub(crate) fn select(&mut self, form: &PreparedForm) -> bool {
        assert!(
            Arc::ptr_eq(&self.resources.library, &form.library),
            "wrong form library"
        );
        if !self.forms.insert(form.id) {
            return false;
        }
        for &(font, code) in form.glyphs.iter() {
            self.codes.entry(font).or_default().insert(code);
        }
        true
    }

    pub(crate) fn write_fonts(
        self,
        sc: &mut SerializeContext,
        chunks: &mut ChunkContainer,
    ) -> KrillaResult<()> {
        if self.forms.is_empty() {
            return Ok(());
        }
        // All codes come from this same library. CID zero is always included by the subsetter.
        if self.resources.sources.as_ref().is_none_or(|sources| {
            sources
                .iter()
                .all(|(id, font)| self.codes.get(id).is_some_and(|used| font.fully_used(used)))
        }) {
            chunks.streams.fonts.push(self.resources.fonts.clone());
            return Ok(());
        }
        for (id, font) in self.resources.sources.iter().flatten() {
            if let Some(used) = self.codes.get(id) {
                font.serialize_selected(sc, chunks, *id, used)?;
            }
        }
        Ok(())
    }
}
