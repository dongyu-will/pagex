# pagex

**面向中文、LaTeX 公式与矢量/位图插图的轻量级 Rust 结构化 PDF 排版服务。**

[English](README.md) · [接口契约](docs/api.md)

`pagex` 接收有序的结构化 JSON 内容块（文本、行内/独立 LaTeX 公式、选择题选项、SVG 图形与内联位图），通过无状态 HTTP 接口输出适合打印与数字阅读的矢量 A4 PDF。底层基于 [RaTeX](https://crates.io/crates/ratex-layout)、[Parley](https://crates.io/crates/parley) 与定制补丁版 [Krilla 0.8.2](vendor/krilla/PATCHES.md)，运行时**无需 Python、浏览器或 TeXLive**。

它专为高频服务端导出设计——题库/练习册是一等场景，同时适用于讲义、笔记集、公式手册和各类结构化资料册，避免无头浏览器或完整 TeX 环境吃满服务器内存与 CPU。

## 为什么选择 `pagex`？

- **极低资源占用**：纯 Rust 单二进制 + `debian:bookworm-slim`（镜像 158 MB），在 **0.5 核 / 256 MiB 内存**、只读根文件系统、无 Linux capability 下稳定运行。
- **Form XObject 预渲染 + 按需字形子集化**：启动时可将共享内容库一次性编译为可单独选中的 PDF Form XObject（`PAGEX_PRERENDER`），支持按导出动态子集化（`subset`）或复用共享字体（`shared`），动态拼卷耗时压到**亚毫秒至个位数毫秒**。
- **开箱即用的结构化排版**：可点击目录、多级原生书签、三档密度（紧凑/标准/宽松）、4/2/1 列选项自动排布、整项避断、参考答案（单/双栏）、长解析续页标记、行内/附录笔记及双向跳转。
- **安全可控的 JSON 契约**：不执行任意脚本、HTML 或 TeX 宏；未知字段、超限请求（> 8 MiB）、非法公式及位图解压炸弹均快速返回 413 / 415 / 422。
- **默认纯开源字体栈**：附带固定版本的开源字体拉取脚本（Noto Serif SC、Noto Sans SC、KaTeX、New Computer Modern Math），同时保留自定义无衬线字体槽位覆盖（`sans.*` / `sans-bold.*` 或兼容旧名 `gb.*`）。

## 实测基准（0.5 核 / 256 MiB Docker）

在默认 `compose.yaml` 容器（`cpus: 0.5`、`mem_limit: 256m`、`PAGEX_WORKERS=2`、`PAGEX_REQUEST_WORKERS=1`、`PAGEX_PAGE_COMPRESSION=3`）与全开源字体栈（约 45 MB 常驻内存）下，使用交替生成的中文 + LaTeX 公式合成数据（选择题、定积分、矩阵；500 项中含 354 个唯一表单）实测：

| 条目数 | 模式 | `Server-Timing` 三次耗时 (ms) | 中位数 | PDF 体积 | 容器内存 (`docker stats`) |
| ---: | :--- | :--- | ---: | ---: | ---: |
| 20 | 动态渲染 | `6.9 / 7.9 / 5.4` | **6.9 ms** | 40.4 KB | 44.84 MiB / 256 MiB |
| 100 | 动态渲染 | `17.0 / 11.4 / 9.9` | **11.4 ms** | 64.1 KB | 45.47 MiB / 256 MiB |
| 500 | 动态渲染 | `38.2 / 93.7 / 104.8` | **93.7 ms** | 179.0 KB | 45.58 MiB / 256 MiB |
| 20 | 预渲染（`subset`，354 表单 / 19 ms） | `1.9 / 1.7 / 1.3` | **1.7 ms** | 49.4 KB | 46.77 MiB / 256 MiB |
| 100 | 预渲染（`subset`） | `5.8 / 4.9 / 3.4` | **4.9 ms** | 103.0 KB | 46.86 MiB / 256 MiB |
| 500 | 预渲染（`subset`） | `15.3 / 9.8 / 8.8` | **9.8 ms** | 327.4 KB | 46.66 MiB / 256 MiB |
| 20 | 预渲染（`shared`，354 表单 / 20 ms） | `0.6 / 0.5 / 0.4` | **0.5 ms** | 49.8 KB | 45.74 MiB / 256 MiB |
| 100 | 预渲染（`shared`） | `5.3 / 3.7 / 3.5` | **3.7 ms** | 103.0 KB | 45.86 MiB / 256 MiB |
| 500 | 预渲染（`shared`） | `13.7 / 9.7 / 8.4` | **9.7 ms** | 327.4 KB | 46.05 MiB / 256 MiB |

*说明：以上数据测自本机 Docker Desktop 环境，容器内存含已加载字体缓冲区；实际耗时随公式复杂度、位图数量和宿主机 CPU 变化。*

## 快速开始

### 1. 拉取开源字体

```sh
./scripts/fetch-fonts.sh
```

脚本会拉取固定版本的 KaTeX `v0.16.22`、`NewCMMath-Regular.otf`、`NotoSerifSC-{Regular,Bold}.otf`、`NotoSansSC-{Regular,Bold}.otf` 及各自许可证到 `resources/fonts/`，并创建空的 `resources/figs/`。

如需挂载自有或商业无衬线字体（如 `.ttc` 集合或 `.otf`/`.ttf`），参见 [scripts/prepare-resources.sh](scripts/prepare-resources.sh) 与[字体槽位说明](docs/api.md#字体槽位说明)。

### 2. Docker Compose 启动

```sh
docker compose up -d --build
./scripts/smoke.sh sample.pdf
```

容器默认仅监听 `127.0.0.1:8787`。提交完整结构化文档示例（含目录、选项、答案、解析与笔记）：

```sh
curl --fail --show-error --max-time 30 \
  -H 'Content-Type: application/json' \
  --data-binary @examples/document.json \
  http://127.0.0.1:8787/render -o document.pdf
```

### 3. 原生运行

```sh
cargo build --release --locked --bin pagex
PAGEX_RESOURCES="$PWD/resources" ./target/release/pagex
```

## 环境变量

| 变量 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `PAGEX_RESOURCES` | 原生 `.` / Docker `/resources` | 含 `fonts/` 与 `figs/` 的资源目录 |
| `PAGEX_BIND` | 原生 `127.0.0.1` / Docker `0.0.0.0` | 监听 IP |
| `PAGEX_PORT` | `8787` | 监听端口 |
| `PAGEX_REQUEST_WORKERS` | `1` | 并发 HTTP 请求线程数（`1` 或 `2`） |
| `PAGEX_WORKERS` | `2` | 单请求内排版与绘制流水线（`2` 并行 / `1` 串行） |
| `PAGEX_PAGE_COMPRESSION` | `3` | 页面内容流 DEFLATE 等级（`1`、`3` 或 `6`） |
| `PAGEX_PRERENDER` | 未设置 | 启动时预渲染为 Form XObject 的基础 JSON 数组路径（≤ 8 MiB） |
| `PAGEX_PRERENDER_FONTS` | `subset` | 预渲染字体策略：`subset`（小体积）或 `shared`（最低延迟） |

## 接口与样例

- `GET /health`：资源与预渲染加载完成后返回 `200 ok`。
- `POST /render`：接受基础二维数组，或 `{"document": {...}, "items": [...]}`（`questions` 作为互斥兼容别名保留）。支持可选 `title`、`author`、`description`、`sections`、`solutions` 与 `notes`。
- 完整契约见 [docs/api.md](docs/api.md)，样例见 [examples/basic.json](examples/basic.json) 与 [examples/document.json](examples/document.json)。

## 本地调试预览（可选）

`scripts/preview/` 提供仅监听本机的调试页（不打进 Docker 镜像）：

```sh
python3 -m venv .venv
.venv/bin/python -m pip install PyMuPDF==1.26.7
.venv/bin/python scripts/preview/server.py
```

访问 `http://127.0.0.1:8788/`。默认加载 `examples/document.json`；也可通过 `PREVIEW_BANK_DIR` 指定本地题库目录。

## 验证

```sh
PAGEX_RESOURCES="$PWD/resources" ./check.sh
```

依次执行格式检查、隐私资源打包检查（`cargo package --list`）、`cargo clippy -- -D warnings`、单元测试、Release 构建以及 `tests/check_service.py` 集成测试。

## 明确不做（v0.1 非目标）

为保持低内存与确定性排版，`pagex` 严格收敛边界：

- 不做 HTML/CSS 排版引擎、任意 TeX 宏执行、复杂表格或代码高亮。
- 不内置鉴权、租户隔离、限流、持久任务队列或套接字读写超时（由业务后端或反向代理承担）。
- v0.1 暂不支持多语言内置文案切换（目录/答案/笔记等为中文；`en` locale 计划在 v0.2 支持）。
- v0.1 暂不提供彩色渲染开关与水印叠加（v0.2 候选）。

## 致谢与协议

- 底层使用仓库内定制补丁版 [Krilla 0.8.2](vendor/krilla/PATCHES.md)（支持页面压缩等级、Form XObject 库、按导出 CID 子集化、纯色灰度转换及有界灰度位图解码）。
- 代码采用 [MIT](LICENSE-MIT) 与 [Apache-2.0](LICENSE-APACHE) 双许可，任选其一。
- `scripts/fetch-fonts.sh` 下载的字体遵循各自上游协议（SIL OFL / MIT）。
