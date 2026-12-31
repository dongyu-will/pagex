# pagex

**Lightweight Rust PDF typesetting service for structured documents, CJK text, and LaTeX math.**

[中文文档](README.zh-CN.md) · [API Reference (中文)](docs/api.md)

`pagex` takes ordered JSON blocks (text, inline/display LaTeX, multiple-choice options, SVG diagrams, and raster images) and emits print-ready vector A4 PDFs over a stateless HTTP API. Powered by [RaTeX](https://crates.io/crates/ratex-layout), [Parley](https://crates.io/crates/parley), and a customized [Krilla 0.8.2](vendor/krilla/PATCHES.md), it needs **no Python, no Chromium, and no TeXLive** at runtime.

Designed for high-frequency server-side exports (question banks, practice workbooks, lecture handouts, formula sheets, and structured notes) where headless browsers or full TeX stacks exhaust server RAM and CPU.

## Why `pagex`?

- **Tiny runtime footprint**: Single Rust binary on `debian:bookworm-slim` (158 MB image). Runs comfortably in **0.5 CPU / 256 MiB RAM** with a read-only root filesystem and zero Linux capabilities.
- **Pre-rendered Form XObjects**: Shared libraries can be compiled once at startup (`PAGEX_PRERENDER`) into individually selectable PDF Form XObjects with optional per-export glyph subsetting (`subset` or `shared`), assembling custom selections in **sub-millisecond to single-digit millisecond** latency.
- **First-class structured layout**: Clickable table of contents, multi-level PDF bookmarks, density presets (`compact` / `standard` / `spacious`), automatic 4/2/1-column choice packing, indivisible items, answer keys (1 or 2 columns), step-by-step explanations with continuation markers, inline or appendix notes, and bidirectional internal links.
- **Strict, safe JSON contract**: No arbitrary scripts, HTML, or TeX macro execution. Unknown fields, oversized payloads (> 8 MiB), invalid formulas, and raster decompression bombs fail fast with HTTP 413 / 415 / 422.
- **100% open-source default fonts**: Ships with a pinned fetcher for Noto Serif SC, Noto Sans SC, KaTeX, and New Computer Modern Math, while keeping a custom sans-serif font slot override (`sans.*` / `sans-bold.*` or legacy `gb.*`).

## Benchmarks (0.5 CPU / 256 MiB Docker)

Measured locally in the default `compose.yaml` container (`cpus: 0.5`, `mem_limit: 256m`, `PAGEX_WORKERS=2`, `PAGEX_REQUEST_WORKERS=1`, `PAGEX_PAGE_COMPRESSION=3`) using the open-source font stack (~45 MB loaded in memory) on synthetic alternating CJK + LaTeX math items (choices, definite integrals, and matrices; 354 unique forms out of 500):

| Items | Mode | Server-Timing (3 runs, ms) | Median | PDF Size | Container Mem (`docker stats`) |
| ---: | :--- | :--- | ---: | ---: | ---: |
| 20 | Dynamic | `6.9 / 7.9 / 5.4` | **6.9 ms** | 40.4 KB | 44.84 MiB / 256 MiB |
| 100 | Dynamic | `17.0 / 11.4 / 9.9` | **11.4 ms** | 64.1 KB | 45.47 MiB / 256 MiB |
| 500 | Dynamic | `38.2 / 93.7 / 104.8` | **93.7 ms** | 179.0 KB | 45.58 MiB / 256 MiB |
| 20 | Prerender (`subset`, 354 forms / 19 ms) | `1.9 / 1.7 / 1.3` | **1.7 ms** | 49.4 KB | 46.77 MiB / 256 MiB |
| 100 | Prerender (`subset`) | `5.8 / 4.9 / 3.4` | **4.9 ms** | 103.0 KB | 46.86 MiB / 256 MiB |
| 500 | Prerender (`subset`) | `15.3 / 9.8 / 8.8` | **9.8 ms** | 327.4 KB | 46.66 MiB / 256 MiB |
| 20 | Prerender (`shared`, 354 forms / 20 ms) | `0.6 / 0.5 / 0.4` | **0.5 ms** | 49.8 KB | 45.74 MiB / 256 MiB |
| 100 | Prerender (`shared`) | `5.3 / 3.7 / 3.5` | **3.7 ms** | 103.0 KB | 45.86 MiB / 256 MiB |
| 500 | Prerender (`shared`) | `13.7 / 9.7 / 8.4` | **9.7 ms** | 327.4 KB | 46.05 MiB / 256 MiB |

*Note: Figures reflect local Docker Desktop execution and include the loaded font buffers in the container footprint. Actual latency depends on formula complexity, images, and host CPU.*

## Quick Start

### 1. Fetch open-source fonts

```sh
./scripts/fetch-fonts.sh
```

This downloads pinned KaTeX `v0.16.22`, `NewCMMath-Regular.otf`, `NotoSerifSC-{Regular,Bold}.otf`, `NotoSansSC-{Regular,Bold}.otf`, and their license files into `resources/fonts/` (creating an empty `resources/figs/` directory).

To use your own licensed sans-serif font (e.g., a `.ttc` collection or custom `.otf`/`.ttf`), see [scripts/prepare-resources.sh](scripts/prepare-resources.sh) and [font slots](docs/api.md#字体槽位说明).

### 2. Start with Docker Compose

```sh
docker compose up -d --build
./scripts/smoke.sh sample.pdf
```

The container binds strictly to `127.0.0.1:8787`. Send a full structured document (chapters, TOC, options, solutions, and notes):

```sh
curl --fail --show-error --max-time 30 \
  -H 'Content-Type: application/json' \
  --data-binary @examples/document.json \
  http://127.0.0.1:8787/render -o document.pdf
```

### 3. Run natively

```sh
cargo build --release --locked --bin pagex
PAGEX_RESOURCES="$PWD/resources" ./target/release/pagex
```

## Configuration

| Environment Variable | Default | Description |
| :--- | :--- | :--- |
| `PAGEX_RESOURCES` | `.` (native) / `/resources` (Docker) | Directory containing `fonts/` and `figs/` |
| `PAGEX_BIND` | `127.0.0.1` (native) / `0.0.0.0` (Docker) | Listen IP address |
| `PAGEX_PORT` | `8787` | Listen port |
| `PAGEX_REQUEST_WORKERS` | `1` | Concurrent HTTP request workers (`1` or `2`) |
| `PAGEX_WORKERS` | `2` | Per-request layout/paint pipeline (`2` pipelined, `1` serial) |
| `PAGEX_PAGE_COMPRESSION` | `3` | DEFLATE level for page content streams (`1`, `3`, or `6`) |
| `PAGEX_PRERENDER` | unset | Path to a base JSON array (≤ 8 MiB) to precompile as Form XObjects at startup |
| `PAGEX_PRERENDER_FONTS` | `subset` | Font strategy for pre-rendered exports: `subset` (smaller PDFs) or `shared` (lowest latency) |

## API Overview

- `GET /health` — returns `200 ok` once resources and pre-rendered forms are loaded.
- `POST /render` — accepts either a bare JSON array (basic mode) or `{"document": {...}, "items": [...]}` (`questions` is accepted as a mutually exclusive alias). Supports optional `title`, `author`, `description`, `sections`, `solutions`, and `notes`.
- See [docs/api.md](docs/api.md) for the complete request schema, limits, and HTTP status codes, and [examples/basic.json](examples/basic.json) / [examples/document.json](examples/document.json) for ready-to-run payloads.

## Local Preview Workbench (Optional)

A loopback-only debug UI is included under `scripts/preview/` (not bundled into the Docker image). With `pagex` running:

```sh
python3 -m venv .venv
.venv/bin/python -m pip install PyMuPDF==1.26.7
.venv/bin/python scripts/preview/server.py
```

Open `http://127.0.0.1:8788/`. Set `PREVIEW_BANK_DIR` to browse a local question bank directory; otherwise it loads `examples/document.json`.

## Verification

```sh
PAGEX_RESOURCES="$PWD/resources" ./check.sh
```

Runs `cargo fmt --check`, private-resource packaging checks (`cargo package --list`), `cargo clippy -- -D warnings`, unit tests, release build, and `tests/check_service.py` (covering document layout, bookmarks, solutions, notes, images, font subsets, concurrency, and preview server guards).

## Non-Goals (v0.1)

`pagex` intentionally stays narrow to keep memory flat and output predictable:

- No HTML/CSS layout engine, arbitrary TeX macros, complex tables, or syntax-highlighted code blocks.
- No built-in authentication, multi-tenant isolation, rate limiting, persistent job queues, or socket read/write timeouts (run behind your backend or reverse proxy).
- No built-in English UI labels yet (`zh-CN` headings/bookmarks in v0.1; locale switching is planned for v0.2).
- No color output toggle or watermark overlay yet (v0.2 candidates).

## Credits & License

- Built on [Krilla 0.8.2](vendor/krilla/PATCHES.md) (vendored with local patches for page compression levels, Form XObject libraries, per-export CID font subsetting, solid grayscale conversion, and bounded grayscale raster image decoding).
- Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- Fonts fetched by `scripts/fetch-fonts.sh` retain their respective upstream licenses (SIL OFL / MIT).
