# 斐常有数（本地离线中学数学题库与统一排版引擎）

**斐常有数**是一套基于 **Rust + Tauri 2 + React/Vite** 的 Windows 离线桌面数学题库系统，集题库管理、原资料目录与原稿 PDF 留存、组卷题篮、错题本、**Retrieval V2 类题推荐**与**统一 Word / PDF / 课堂触控 HTML 导出引擎**于一体。本仓库保存程序源码、数据协议、固化自动化流水线与里程碑归档文档；正式题库、构建缓存及个人导出均保留在本地忽略目录，不提交至 Git。

---

## 一、快速启动与日常开发

> **首次克隆初始化**（一键探测/安装依赖及环境变量说明见 [CONTRIBUTING.md](CONTRIBUTING.md)）：
> ```powershell
> # 检查当前环境缺项（只读）
> powershell -NoProfile -ExecutionPolicy Bypass -File migration\setup-dev.ps1 -CheckOnly
> # 一键安装前端依赖并预热 Cargo 锁定缓存（未装 Rust GNU 工具链时可加 -InstallToolchain）
> powershell -NoProfile -ExecutionPolicy Bypass -File migration\setup-dev.ps1 -InstallToolchain
> ```

| 场景 | 命令 / 入口 | 说明 |
| --- | --- | --- |
| **启动桌面开发版** | 双击根目录 [启动斐常有数.cmd](启动斐常有数.cmd) | 增量检查并编译 Rust 后端至 `dev-runtime/feichang-math.exe`，启动仅监听 `127.0.0.1:5173` 的 Vite 前端实时加载；前端保存即热更新，Rust 改动关闭窗口后重新双击（首次缺缓存时自动拉取锁定依赖，加 `-Offline` 可严格离线） |
| **仅启动前端 UI（不含后端）** | `npm --prefix frontend run dev` | 仅启动普通 Vite 开发服务用于纯前端界面调试，不加载 Rust 后端及桌面端配置 |
| **显式构建 / 检查** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\run-dev.ps1 -Build [-Check]` | `-Build` 强制重编；追加 `-Check` 仅校验不启动窗口 |
| **Word 隐藏真渲染验收** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\convert-word-to-pdf.ps1 -DocumentPath <绝对docx> -OutputDirectory <独立目录>` | 调用本机 WPS 隐藏独立进程转 PDF 并记录源哈希与引擎；也可直接拖放至 [Word转PDF.cmd](Word转PDF.cmd) |
| **定向回归检查** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\check.ps1 -Module All`<br>或 `npm --prefix frontend run check:state` / `check:service` | 按需选 `State` / `Service` / `Core` / `Frontend` / `All`；手工运行 Rust 单包测试用 `rustup.exe run 1.94.0-x86_64-pc-windows-gnu cargo test -p math-bank-core` |
| **发行安装包（仅明确授权时）** | `migration/build-personal-installer.ps1` | 需先按 [migration/webview2-installer.md](migration/webview2-installer.md) 锁定哈希获取微软离线 WebView2 安装器 |

> **开发环境**：Windows 10/11 x64、Rust 1.94.0 GNU（MinGW-w64）、Node.js 20+、Python 3.12+（仅用于历史内容兼容工具、离线校验脚本与固化制作流水线，程序运行与排版导出不依赖 Python）。
> **正式题库保护**：`dev-runtime/` 已被 [.gitignore](.gitignore) 忽略，新克隆仓库首次启动默认使用空白本地工作区；若本机已部署正式题库副本（通常位于 `dev-runtime/test-data/workspace`），一切自动测试、试导入、排版验收与维护演练必须在独立临时目录中运行，严禁对正式工作区做破坏性写入。

---

## 二、项目目录总览

```text
<repo>/
├── crates/               # Rust 工作区：core（存储/协议/检索/打印规则）、render（DOCX/PDF/课堂HTML）、desktop（Tauri 2 桌面与 CLI）
├── frontend/             # React + TypeScript + Vite 桌面前端源码与测试
├── backend/              # 历史 Python 内容解析、转录校验与 course CLI 兼容转发层（无排版实现）
├── tests/                # Python 内容语义与路由兼容测试
├── content/              # 内容交换与检索协议：schema.json、retrieval*.schema.json、63 模型与教材目录种子、examples/、outbox/ 模板
├── dev-runtime/          # （本地忽略目录，首次运行按需生成）开发版可执行程序（feichang-math.exe、resources/）与可选本地题库工作区（test-data/workspace）
├── pipelines/            # 固化自动化流水线：png2svg/（数学图转曲闭环）与 retrieval_v2/（V2 混合批处理）
├── docs/                 # 分类归档的里程碑验收总报告、架构审查报告与公式/排版标准研究文档
├── migration/            # 开发启动/构建/回归脚本、WPS 转 PDF、SVGO app_safe_p4 优化器及 vendor/ 离线运行时
├── tools/                # 辅助模板工具（word-template/）
├── .build/               # （本地忽略目录，首次运行按需生成）本地打包工具（installer-tools/、gnu-linker.exe、feichang-splash.exe）及按需生成的 Cargo 增量缓存（cargo-gnu/）
└── 根目录入口与规范       # 启动斐常有数.cmd、Word转PDF.cmd、Cargo.toml、CONTRIBUTING.md、AGENTS.md、数据包协议.md、打印图片规则.md 等
```

详细目录与启动边界见 [开发启动与目录.md](开发启动与目录.md)。

---

## 三、核心架构与能力

### 1. 统一存储、完整性与安全基线（`crates/core`）
- **课程数据包 v3**：唯一支持 `format: "math-bank-course"`、`version: 3`；每题强制稳定 `source_key`，`pages` 作为唯一语义正文源（严禁 `current_content` / `source_original_html` / `source_pages` 冗余字段）。
- **P2-G 题干无损去重**（`crates/core/src/stem.rs`）：当 `stem_html` 与 `pages` 按 `<div class="source-page">…</div>` 拼接结果逐字节一致时，SQLite 省略冗余 `stem_html` 并在读取层透明还原；支持 `workspace compact-db` 幂等收敛。
- **P2-O 统一静态 SVG 安全基线**（`crates/core/src/svg_safety.rs`）：基于 `quick_xml` 校验单 `<svg>` 根、真实嵌套深度 ≤ 128、元素数 ≤ 200,000，严格拒绝 `<script>`/`<style>`/`<foreignObject>`/动画/DTD/实体/外部引用；新制题图强制全路径转曲（零 `<text>`/`<tspan>`）。
- **资产与原稿完整性**：资产服务读取时实测 SHA-256 校验（P1-B）；原始 PDF 在本地以 `gzip9 (mtime=0)` 无损保存为 `originals/<SHA256>.pdf.gz`，下载与恢复前均校验原始大小、SHA-256 及 PDFium 可读性。
- **P1-A 离线只读巡检与可回滚维护**：`workspace space-report`、`gc-assets`、`prune-recovery`、`compact-db` 及 `retrieval inspect-snapshot` / `validate --data-dir` 的只读入口执行零写入并拒绝存在未 checkpoint 的 WAL/SHM/journal 伴生文件。
- **备份恢复与会话隔离**：恢复前校验完整 ZIP、资产哈希与原稿字节并保留恢复前备份；恢复后自动切换进程 `workspaceSession` 令牌（P1-C），拒绝旧会话的迟到写入或导出；后台异步任务通过 `tokio::sync::Semaphore` 有界并发并带原子取消边界与终态落盘告警（P1-D）。

### 2. 统一资产策略与出版级公式规范
- **数学图形（SVG-First）**：几何图、坐标系、函数图、数轴、网格、统计图、代数拼图与流程图优先采用 **LaTeX/TikZ → XeLaTeX → `dvisvgm --no-fonts` 全路径转曲 → `SVGO app_safe_p4`** 纯矢量 `.svg`（`migration/svg-optimize/optimize-svg.mjs`）。
- **非数学图片**：彩色插图、实物照片与连续色调图像采用近无损 **WebP (`q=92`)**；16 色 4-bit 阴影峰值锁定灰度 PNG 仅作明确位图兜底；严禁打包整题文字截图、1428px 文字画布 SVG 或未引用孤儿资产。
- **出版级数学排版**：正文与题图统一采用 **SimSun（宋体）处理中文及教材关系符 `≌`/`∥`**、**Times New Roman 处理数字/斜体变量/正体单位与常用运算符**、**Cambria Math / `latinmodern-math.otf` 兜底缺失几何符号与结构骨架**。正文与答案全部采用标准 MathML（零 LaTeX 泄漏、零全角运算符入 `<math>`、零 `<mtext>²</mtext>` 假上下标、多字母线段逐字拆 `<mi>`、零 OCR 叠字）。

### 3. 统一 Rust 导出引擎（`crates/render` + `crates/desktop`）
- **三入口共用引擎**：目录导出、组卷题篮、制作预览 `course preview` 统一经 `ExportService` 执行，完全无 Python 排版依赖。
- **Word（DOCX）**：原生可编辑正文与 **OMML** 数学公式，支持有界双线程并行 SVG 栅格化与流式 ZIP 写入；大题按目标可写行数自动抵扣图旁净空，短选择/填空支持最多四图共排与局部图带均衡。完整排版与尺寸规则见 [打印图片规则.md](打印图片规则.md)。
- **原生 PDF**：隐藏独立 WebView2 按 A4 版心预算排版并经固定哈希 **PDFium** 专用线程校验页数、结构与矢量映射后原子发布。
- **离线课堂 HTML**：复用 `crates/render/resources/classroom/` 共享模板与运行时，单文件内嵌全部图片，支持原目录直达、多来源切换、续页、板书、题图拖动缩放/复制/复位与离线保存重开。

### 4. Retrieval V2 与推荐边引擎（`crates/core/src/retrieval*`）
- **双协议架构**：外部独立交付 `math-bank-retrieval` v2（`version: 2`, `semantic_version: 2`, `quality_version: 1`，基于 [63 模型种子](content/retrieval.models.seed.json) 的分问 `model_id`/`secondary_models`/`solution_summary`/`taxonomy_intents`）与可选 `math-bank-edges` v1 推荐边包；数据库内以 gzip 存储 `solution_drafts`、以 compact edges v2 存边并配反向索引（`recommendation_edge_bindings`）与 SQLite `update_hook` 语义缓存失效。
- **三层答案隔离**：`answer_html`（正式答案）、`solution_drafts`（AI 待审草稿，教师版自动标【AI参考解析（待教师审核）】，人工采纳后转正）与 `retrieval_profiles`（检索骨架）严格分离；学生版导出零答案泄漏。

### 5. 固化自动化制作流水线（`pipelines/`）
- [pipelines/png2svg/](pipelines/png2svg/README.md)：基于本机 `gemini-web` MCP 的数学题图 PNG → TikZ → 转曲 SVG 自动闭环（支持 3 并发、原图纠偏自检、`v6_tnr_100cap` 字体字号门禁、独立新会话视觉 Judge 与交互对比页）。
- [pipelines/retrieval_v2/](pipelines/retrieval_v2/README.md)：面向大规模题库的 Retrieval V2 混合批处理流水线（S0 预检 → S2 盲解 → S3 制图 → S4 分类 → S5 逆边镜像与无向去重 → S6 跨型号独立盲审与闭环 → S7 全库补判）。

---

## 四、常用 CLI 与测试命令速查

以下 CLI 均由开发版编译产物 `dev-runtime/feichang-math.exe` 提供。请在仓库根目录运行，传给子命令的所有输入、数据及输出路径均须为绝对路径，且验证均在独立临时目录执行：

```powershell
$exe = Join-Path (Get-Location) 'dev-runtime\feichang-math.exe'

# 1. 课程包制作、校验与三格式预览（详情见 migration/课程制作CLI.md）
& $exe course build --manifest <绝对manifest.json> --assets <绝对assets.json> --output <绝对课程.zip> --revision 1 --require-figure-complexity --require-panel-grid
& $exe course validate <绝对课程.zip>
& $exe course preview <绝对课程.zip> --output <绝对预览目录> --formats html docx pdf

# 2. Retrieval V2 与推荐边校验/导入（离线只读快照须无 WAL/SHM/journal）
& $exe retrieval inspect-snapshot --data-dir <绝对隔离工作区>
& $exe retrieval validate --sidecar <绝对retrieval_v2.json> --data-dir <绝对隔离工作区>
& $exe retrieval edges-validate --sidecar <绝对edges.json> --data-dir <绝对隔离工作区>

# 3. 离线空间巡检与维护 dry-run（P1-A 零写入）
& $exe workspace space-report --data-dir <绝对隔离工作区>
& $exe workspace gc-assets --dry-run --data-dir <绝对隔离工作区>
& $exe workspace compact-db --dry-run --data-dir <绝对隔离工作区>
```

---

## 五、核心文档导航

| 文档 | 内容 |
| --- | --- |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 协作开发指南：Fork + PR 流程、首次环境初始化、依赖锁定与提交前验证矩阵 |
| [AGENTS.md](AGENTS.md) | 开发者与 AI 代理的任务导航、正式库保护边界、WPS 验收与最小完整测试原则 |
| [开发启动与目录.md](开发启动与目录.md) | 源码开发启动、增量编译、`run-dev.ps1` 与目录职责说明 |
| [数据包协议.md](数据包协议.md) | `math-bank-course` v3 协议、导入预览、整题打印结构、P2-G/P2-O 与独立检索 sidecar 边界 |
| [打印图片规则.md](打印图片规则.md) | Word / PDF / 屏幕预览 / 课堂 HTML 统一图文尺寸、复杂度、局部图带、留白与页尾紧凑规则 |
| [项目AI填写说明.md](项目AI填写说明.md) | 本地 JSON 交换协议、安全边界与八类教材级答案 MathML 范本 |
| [content/README.md](content/README.md) | 内容交换 Schema、目录与检索模型种子说明 |
| [migration/README.md](migration/README.md) | 构建、测试、离线依赖（WebView2/PDFium/字体）、WPS 转 PDF 与发行打包指南 |
| [migration/current-status.md](migration/current-status.md) | 当前各模块实现与验证状态总表 |
| [migration/统一导出引擎.md](migration/统一导出引擎.md) | `ExportService` 调用链、打印回归与测试归属 |
| [migration/课程制作CLI.md](migration/课程制作CLI.md) | `course` CLI 完整用法与布局诊断说明 |
| [pipelines/README.md](pipelines/README.md) | 数学图转曲闭环与 Retrieval V2 混合批处理流水线入口 |
| [docs/README.md](docs/README.md) | V2 全库验收总报告、后端架构审查与 T110–T113 优化归档索引 |
