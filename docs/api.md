# PDF 生成接口

服务仅适用于可信后端内网调用。无内置鉴权、租户隔离、限流或持久队列。上线时由业务后端校验用户与题目权限，限制请求规模与等待时间。不要把渲染端口直接暴露给公网。

## GET /health

资源加载成功后才监听端口。成功返回 HTTP 200 与纯文本 `ok`。健康检查与 PDF 生成共享请求循环，长任务期间也会等待。

## POST /render

```sh
curl --fail --show-error --max-time 30 \
  -H 'Content-Type: application/json' \
  --data-binary @examples/basic.json \
  http://127.0.0.1:8787/render -o sample.pdf
```

基础模式的请求体是非空二维数组，按顺序排版。每项第一项是非空标签，随后至少一项内容。每项都由类型和值组成，见 [基础样例](../examples/basic.json) 与 [完整文档样例](../examples/document.json)。

| 类型 | 值 | 说明 |
|---|---|---|
| tag | 字符串 | 文档模式按条目顺序自动编号。基础模式下形如 `0001 / Q14` 的编号标签也按序编号，其余标签原样显示 |
| text | 字符串 | 普通文本，换行用 JSON 的 \n |
| inline | 字符串 | 行内 LaTeX，去掉定界符 |
| block | 字符串 | 独立公式，同样去掉定界符 |
| opt | 字符串 | 选项开头，如 `"A. "`，后接文本或公式 |
| asset | 数组 | SVG 资源键、缩放、宽、高、标签列表 |
| image | 对象 | 内联位图 `{"data":"<base64>","max_width":...,"max_height":...}`，支持 PNG/JPEG/WebP（单张解码后 ≤ 2 MiB，自动转为 8 位灰度，透明通道合成到白底，连续图片可并排排版） |

传入公式时用 JSON 序列化器转义反斜杠。图形示例如下。

```json
["asset", ["figs/triangle.svg", 0.5, 640, 360, [[20, 40, 16, "A"]]]]
```

标签依次为中心 x、中心 y、字号、LaTeX，前三项使用缩放前的图形坐标。资源键只匹配启动时已加载的 SVG。黑白版会将 SVG 的纯色填充和描边转为灰度。渐变和内嵌位图请在导入前转为灰度。图形应提前去掉由服务另绘的标签。使用稳定、唯一的文件名，避免不同资料共用同一个临时编号。资源变更时同步更新引用，并重启服务。

## 目录、书签和页码

需要文档结构时，可将同一个内容数组放在 `items`（推荐）或兼容别名 `questions` 中（两者互斥，不能同时传入，也不能同时省略），同时传入 `document`。原数组请求仍直接生成 PDF，预渲染文件保持原数组格式。

```json
{
  "document": {
    "title": "微积分导学示例",
    "author": "pagex",
    "description": "Structured handout with chapters and math",
    "density": "compact",
    "chapter_numbering": "chinese",
    "sections": [
      {"start": 1, "path": ["高等数学", "一元微分", "导数计算"]},
      {"start": 2, "path": ["线性代数", "矩阵"]}
    ]
  },
  "items": [
    [["tag", "01"], ["text", "求导数。"], ["inline", "y=x^2"]],
    [["tag", "02"], ["text", "写出二阶单位矩阵。"]]
  ]
}
```

- `title` 可选，省略时默认使用「练习册」。`author` 与 `description` 可选，仅在传入时写入 PDF 元数据（`description` 映射到 PDF Info `Subject`）。标题、作者、描述和各层目录名称均限 128 个字符，不能含控制字符。各页不显示页眉，页脚仅显示居中页码。有目录时从目录开始计页，无目录时直接显示正文。
- 旧请求请移除 `cover`、`answer_space_mm`、`duplex`、`subject`、`keywords`、`header`、`footer`、`independent_pages`、`qr_codes` 和 `watermark`。未知字段返回 422。
- `sections` 按本次组卷后的题目位置填写，首项从 1 开始，严格递增，每段持续到下一项之前。路径为 2 至 12 层纯文本，前两层是学科和章节，后续层级进入原生书签。印刷文字需在中文字体覆盖范围内。
- 目录按首次出现顺序汇总同名路径，保留正文题序。目录按学科分组，每章只列首个起始页，点击整行跳转。跨章后再次出现的章节可在 PDF 书签中按起始题号定位各段。点击正文、答案或解析页底部的页码可返回目录。
- 省略或清空 `sections` 时不生成目录。带目录时先计算分页再绘制，未命中预渲染的题目需要额外排版。

### 排版选项

选项放在每次请求的 `document` 中。页面为 A4，左右边距均为 14 mm，页码在页脚居中。各字段可独立省略，未知取值返回 422。

| 字段 | 默认值 | 可选效果 |
|---|---|---|
| `density` | `standard` | `compact` 题后加 6 pt，适合查阅。 `standard` 在题间弹性分配 34 至 46 pt。 `spacious` 题后留 25 mm。三档也分别调整答案和解析间距，字号不变。 |
| `chapter_numbering` | `chinese` | `chinese` 第一章、`arabic` 第1章、`decimal` 02.01、`none` 隐藏章号。每学科按章节首次出现的顺序重新编号，重复章节沿用原编号。 |
| `chapter_headings` | `all` | 正文章节标题可在每段显示（`all`）、仅首次出现时显示（`first`）或关闭（`none`）。 |
| `contents` | `compact` | `compact` 按学科列出章节名称和起始页，`by_subject` 每学科另起目录页，`none` 隐藏目录页并保留原生书签。需提供 `sections`。 |
| `question_numbering` | `dot` | `dot` 显示 1.，`parentheses` 显示 (1)。正文与附录共用格式。 |
| `answer_columns` | `2` | 参考答案可传数字 `1` 或 `2`，长解析始终单栏。 |

若要生成紧凑版，可用 `{"title":"复习题","density":"compact","chapter_headings":"first"}` 作为文档设置。

### 数字阅读

以下示例展示两题的 `document` 结构。解答数组须与题目顺序一致。跳转按本次组卷位置建立，允许同一道题出现多次。

```json
{
  "title": "随堂练习",
  "solutions": [
    {"answer": [["inline", "x=2"]], "explanation": [["text", "两边同时除以 2。"]]},
    {"answer": [["text", "D"]], "explanation": [["text", "代入各选项验证。"]]}
  ]
}
```

- 练习版默认省略 `solutions`。答案版传入与题目等长的 `solutions`，每项仅含 `answer`。解析版为每项增加 `explanation`，如上例。两种字段均使用非空的正文元素数组，不带 tag。仅部分题提供解析会返回 422。
- 点击题号跳到答案，答案版默认按题号从左到右逐行排列，每行两题，最后单独一题靠左，整行一起换页，点击题号返回原题。解析版也可点击题号返回原题，长解析按行续页并标注「续」。完整请求受 8 MiB 限制，解答插图需放入资源目录。
- `notes` 可选，为与题目等长的数组，无笔记的位置传 `null`，有笔记的位置传非空元素数组（可含 `text`、`inline`、`block`、`image`）。解析版与单栏答案版中笔记紧随该题解析/答案下方并以细线分隔；练习版与双栏答案版中笔记在文末独立成「个人笔记」附录，目录右上角与原生书签提供跳转，题号支持与正文双向跳转。全为 `null` 时不生成空附录。

## 响应和边界

成功返回 HTTP 200、`application/pdf`、`Cache-Control: private, no-store`。直接读取二进制响应。响应头 `Server-Timing: render;dur=...` 以毫秒计时，包括读取请求体与生成 PDF，不含排队和响应传输。

| HTTP | 处理 |
|---|---|
| 404 | 检查路径与方法 |
| 413 | JSON 超过 8 MiB，缩小请求 |
| 415 | 设置 application/json |
| 422 | 检查 JSON、题目格式、公式或图形键，错误正文为纯文本 |
| 500 | 渲染异常，记录请求标识并检查服务日志 |

当前每次处理一份资料。每批 8 项，跨批连续分页，整项避断，四个单行选项按最长项自动排为四列、两列或一列。生成前完成语法校验，尤其检查不完整的分隔符和矩阵末行空单元格。返回成功不保证原始公式的语义正确。服务未内置套接字读写超时，请由业务后端或反向代理在转发前缓冲完整请求体，并自行处理对外下载文件名、权限检查与超时。

## 字体槽位说明

服务从 `${PAGEX_RESOURCES}/fonts/` 加载字体（默认通过 `./scripts/fetch-fonts.sh` 拉取全开源字体栈）：

- **正文字体（可选成对）**：`NotoSerifSC-Regular.otf` 与 `NotoSerifSC-Bold.otf`（须同时存在或同时省略）。
- **无衬线字体（必选，用于题号、页码、目录、标签及回退）**：
  - 默认：`NotoSansSC-Regular.otf` 与 `NotoSansSC-Bold.otf`（须同时存在）。
  - 自定义覆盖：放入 `sans.{ttc,otf,ttf}`（或兼容旧文件名 `gb.{ttc,otf,ttf}`），优先级高于 `NotoSansSC-*`；可选放入 `sans-bold.{otf,ttf}` 指定粗体，若未提供则在 TTC 集合中自动查找字重 ≥ 600 的非斜体子字重。
- **数学字体**：`KaTeX_*.ttf`（至少包含 `Main-Regular`、`Math-Italic`、`AMS-Regular`、`Size1-Regular`）与 `KaTeX_CM.otf`（`NewCMMath-Regular.otf`）。
