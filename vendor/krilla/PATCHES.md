# Krilla 0.8.2

Local copy of the crates.io release from [upstream commit 3ffdf05](https://github.com/LaurenzV/krilla/tree/3ffdf0588cf98050aad6edba51ca70162e1fb5b5/crates/krilla).
The upstream licenses are in LICENSE_MIT, LICENSE_APACHE and icc/LICENSE.

- `serialize.rs`, `lib.rs`, `page.rs` and `stream.rs` expose a DEFLATE level for page contents. Other streams retain level 6. The memoization key includes the level.
- `serialize.rs`, `content.rs` and `text/{cid,type3,mod}.rs` avoid cloning font handles in the glyph loop and check the LastResort font name once per run.
- `interactive/annotation.rs` uses primitive floating-point constants to avoid deprecated imports.
- `forms.rs`, `serialize.rs` and `surface.rs` compile text and vector paths into individually selectable Form XObjects. Each library reserves its own reference range and defaults to frozen CID fonts. An export adds only selected form chunks and draws request-specific labels in a separate font namespace.
- With `FormBuilder::with_font_subsetting()`, `content.rs` records the font and code pairs used by each form. `forms.rs` unions the selected codes per export. `text/cid.rs` subsets the original glyphs and maps unchanged form codes to compact CIDs via a Type 0 encoding CMap. ToUnicode remains keyed by the form codes. A complete selection reuses the frozen fonts.
- `page.rs` reserves the compressed stream size plus PDF dictionary and trailer space through `serialize.rs`. This avoids retaining oversized buffers across thousands of solution pages.
- `SerializeSettings::grayscale_solid_colors` converts solid RGB fills and strokes to gray in `content.rs`. The PDF service enables it for vector figures. Images and gradients retain their original colors.
- `surface.rs` skips `Drop` assertions while unwinding so worker `catch_unwind` can recover cleanly.
- `graphics/image.rs` adds `Image::from_raster_grayscale` for eager PNG/JPEG/WebP validation and 8-bit grayscale embedding (passing through grayscale JPEGs and compositing alpha onto white) and `Image::raster_dimensions` for header-only dimension validation before pixel decoding.

On upgrade, run the service checks and compare level 6 with the previous renderer. Compare decoded page commands, embedded font streams, extracted text and rasterized pages across levels.
