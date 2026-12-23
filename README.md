# 斐常有数（本地离线中学数学题库与统一排版引擎）

**斐常有数**是一套基于 **Rust + Tauri 2 + React/Vite** 的 Windows 离线桌面数学教学工作台（当前源码与个人打包版本 **v1.1.1**），集题库检索、原资料目录与原稿 PDF 留存、组卷题篮、错题本、**Retrieval V3 原子模型与聚类类题推荐**与**统一 Word / PDF / 课堂触控 HTML 导出引擎**于一体。

- **纯本地离线运行**：题库、题图、原卷 PDF 与个人题篮/错题全部保存在本地 `data/workspace` 目录，日常备课与导出不依赖云端服务或 Python/Word 环境。
- **面向体验与教学**：[GitHub Releases](https://github.com/6sea6/feichangyoushu/releases) 提供开箱即用的 Windows x64 安装包，内置 **6 套精选八年级数学示例试卷（134 题，含矢量图、AI 解析草稿、329 条互相推荐边与 6 份原卷 PDF）**，安装后即可直接体验搜索、组卷、类题推荐、原卷对照与三格式导出。

---

## 一、下载与安装（体验版 / 发布版）

1. 前往 [GitHub Releases](https://github.com/6sea6/feichangyoushu/releases/latest) 下载 `FeichangMath-1.1.0-x64-setup.exe`（安装包约 35 MB，未内置离线 WebView2 Runtime）。
2. **系统要求**：Windows 10 / Windows 11 64 位。Windows 11 默认自带 Microsoft Edge WebView2，双击安装即可直接打开；若系统缺少 WebView2，安装程序会在联网状态下自动引导安装。
3. **内置示例题库**：首次启动时自动在安装目录 `data/workspace` 解包 6 套示例试卷（如已有 `bank.sqlite3` 不会覆盖本地数据；卸载时也会保留用户数据目录）：
   - 第14章 全等三角形：`第14章素能测评卷`（24 题）
   - 第15章 轴对称：`第15章素能测评卷`（24 题）
   - 第17章 因式分解：`第17章素能测评卷`（24 题）
   - 第18章 分式：`第18章素能测评卷`（24 题）
   - 第19章 二次根式：`第19章素能测评卷`（22 题）
   - 第20章 勾股定理：`第20章 学业水平测试题`（16 题）
4. **上手建议**：
   - 在顶部搜索框输入数学模型俗称、简称或错别字（如 `将军饮马`、`手拉手`、`中垂线`、`K字型`、`十字相乘`、`勾古定理`、`分母有理化`）体验四层受控模糊匹配与实时题数联想下拉。
   - 打开任意题目查看 **Retrieval V2 模型归属与相似类题推荐**，点击即可加入题篮或切换原卷 PDF。
   - 在**题篮**中勾选「显示分值」体验选填大题统一分值汇总标题，并一键导出可编辑 **Word（OMML 公式）**、**原生 A4 PDF** 与**离线课堂触控 HTML**（支持学生版与教师答案版三模式）。

> **说明**：发布版安装包为个人构建、未购买商业代码签名证书，Windows SmartScreen 首次运行时可能提示未知发布者，核对 Release 页面附带的 SHA-256 校验值后选择「仍要运行」即可。

---

## 二、快速启动与日常开发

| 场景 | 命令 / 入口 | 说明 |
| --- | --- | --- |
| **启动桌面开发版** | 双击根目录 [启动斐常有数.cmd](启动斐常有数.cmd) | 增量检查并编译 Rust 后端至 `dev-runtime/feichang-math.exe`，启动仅监听 `127.0.0.1:5173` 的 Vite 前端实时加载；前端保存即热更新，Rust 改动关闭窗口后重新双击 |
| **显式构建 / 检查** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\run-dev.ps1 -Build [-Check]` | `-Build` 强制重编；追加 `-Check` 仅校验不启动窗口 |
| **定向回归检查** | `pwsh -NoProfile -File migration/check.ps1 -Module All` | 按需选 `State` / `Service` / `Core` / `Frontend` / `All`；Rust 单包测试用 `cargo test -p math-bank-core` / `math-bank-render` / `math-bank-desktop` |
| **生成内置种子题库** | `cargo run -p math-bank-core --example build_workspace_seed -- <工作区目录> <输出seed.zip>` | 仅打包 `bank.sqlite3` 及在用 `assets/`、`originals/`（排除孤儿资产与 `manifest.json`），供安装器首启自动初始化 |
| **打包个人安装包** | `migration/build-personal-installer.ps1 -OutputDirectory <新目录> [-SeedWorkspaceZip <seed.zip>] [-OfflineWebView2] -Candidate` | 默认采用 `downloadBootstrapper` 模式（不含离线 WebView2）；追加 `-OfflineWebView2` 可按 [migration/webview2-installer.md](migration/webview2-installer.md) 打入微软离线 Runtime |
| **可选 WPS 真渲染对照** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\convert-word-to-pdf.ps1 -DocumentPath <绝对docx> -OutputDirectory <独立目录>` | 日常以内置 Rust 引擎原生 PDF / 课堂 HTML / DOCX OMML 检查为主；需核验外部 WPS 渲染差异时按需调用，或直接拖放至 [Word转PDF.cmd](Word转PDF.cmd) |

> **开发环境**：Windows 10/11 x64、Rust 1.94.0 GNU（MinGW-w64）、Node.js 20+、Python 3.12+（仅用于历史内容兼容工具、离线校验脚本与固化制作流水线，程序运行与排版导出不依赖 Python）。
> **正式题库保护**：本机完整开发题库位于被 Git 忽略的 `dev-runtime/test-data/workspace`（当前 `2,259` 题、`1,117` 批准资产、`118` 份压缩原稿 PDF，投影版本 `v20`，含 `2,534` 个分问聚类与 `36,714` 条推荐边）。一切自动测试、试导入、排版验收与维护演练均应在独立临时目录中运行，不直接修改正式工作区。

---

## 三、项目目录总览

```text
├── crates/               # Rust 工作区：core（存储/搜索/协议/检索/打印规则）、render（DOCX/PDF/课堂HTML）、desktop（Tauri 2 桌面与 CLI）
├── frontend/             # React + TypeScript + Vite 桌面前端源码与 Playwright 测试
├── backend/              # 历史 Python 内容解析、转录校验与 course CLI 兼容转发层（无排版实现）
├── tests/                # Python 内容语义与路由兼容测试
├── content/              # 内容交换与检索协议：schema.json、retrieval*.schema.json、120 原子模型与六册人教版教材目录种子
├── dev-runtime/          # 开发版可执行程序与本机工作区（Git 忽略）
├── pipelines/            # 固化自动化流水线：png2svg/（数学图转曲闭环）与 retrieval_v2/（制包、答案审校与 V2 批处理）
├── docs/                 # 分类归档的里程碑验收总报告、架构审查报告与公式/排版标准研究文档
├── migration/            # 开发启动/构建/回归脚本、WPS 转 PDF、SVGO app_safe_p4 优化器与离线打包脚本
├── tools/                # 辅助模板工具（word-template/）
└── 根目录入口与规范       # 启动斐常有数.cmd、Word转PDF.cmd、Cargo.toml、AGENTS.md、数据包协议.md、打印图片规则.md 等
```

详细目录与启动边界见 [开发启动与目录.md](开发启动与目录.md)。

---

## 四、核心架构与能力

### 1. 受控模糊搜索、实时联想与教材体系（`crates/core/src/search.rs`、`projection.rs`）
- **四层受控检索**：精确编号/题号直达 → 精确/核验俗称同义词（`将军饮马`、`造桥选址`、`蚂蚁爬行`、`手拉手`、`K字型`、`双勾股`、`等面积法`、`中垂线`、`翻折`、`HL`、`十字相乘`、`分组分解`等）→ 紧跨度词内有序简称（屏蔽 2 字跨字误匹配）→ 零命中时的单字 Damerau-Levenshtein 纠错回退（屏蔽章节编号与短词）+ Retrieval V2 解法摘要低权重精确召回（支持 `半角`、`分母有理化`、`增根`、`SAS` 等细分技法）。
- **相关度分层、中文输入防抖与实时下拉**：主模型对口题优先于整章粗归属综合题；顶部搜索框支持 IME 组合输入防抖、带实时题数与匹配类型的联想下拉，教材节点候选可直接切换目录筛选。
- **六册人教版教材归位**：结合人工归位、课时自然归位与 Retrieval V2 模型节点回退，将周末作业、月考与测评卷自动映射到对应教材章节。

### 2. 统一存储、完整性与安全基线（`crates/core`）
- **课程数据包 v3**：唯一支持 `format: "math-bank-course"`、`version: 3`；每题强制稳定 `source_key`，`pages` 作为唯一语义正文源，非题目知识卡片随原课时绑定展示但不编号、不报缺答。
- **题干无损去重与种子包校验**：SQLite 省略与 `pages` 逐字节一致的冗余 `stem_html` 并在读取层透明还原；首启种子包解包与构建脚本均执行严格白名单校验，安装失败时保留错误日志与弹窗提示。
- **统一静态 SVG 安全基线**（`crates/core/src/svg_safety.rs`）：基于 `quick_xml` 校验单 `<svg>` 根、嵌套深度与元素上限，严格拒绝脚本/样式/外部引用与动画；新制数学图强制全路径转曲（零 `<text>`/`<tspan>`）。
- **资产与原稿完整性**：资产读取实测 SHA-256 校验；原始 PDF 以 `gzip9 (mtime=0)` 无损保存为 `originals/<SHA256>.pdf.gz`；离线只读快照巡检零写入并拒绝未 checkpoint 的伴生日志；备份恢复自动切换进程 `workspaceSession` 令牌，后台导出与维护任务有界并发且支持取消。

### 3. 统一 Rust 导出引擎与出版级排版（`crates/render` + `crates/desktop`）
- **三入口共用引擎**：目录导出、组卷题篮、制作预览 `course preview` 统一经 `ExportService` 执行，完全无 Python 排版依赖。
- **题篮分值与答案排版**：题篮默认不继承原卷分值，支持按大题自动汇总选填统一分值标题；支持学生版零答案泄漏与教师版三种答案排布（`inline_full`、`end_compact`、`end_full`），含递等式等号竖直对齐、作图题答题区自适应网格尺寸放大与跨页合页算法。
- **Word（DOCX）**：原生可编辑正文与 **OMML** 数学公式（含一元正负号紧凑间距与上下标兼容处理），支持并行 SVG 栅格化合白与流式 ZIP 写入。完整排版与尺寸规则见 [打印图片规则.md](打印图片规则.md)。
- **原生 PDF 与离线课堂 HTML**：原生 A4 PDF 经独立 WebView2 与固定哈希 **PDFium** 校验后原子发布；单文件离线课堂 HTML 内嵌全部图片，支持原目录直达、**卡片目录动态多列自适应布局**（≤15 项保留经典 3×5，16–35 项按标题宽与视口安全底线自动择优 4×5 至 5×7 单页展示，超量自动均衡分页并内建三尺寸布局诊断）、多来源切换、续页、板书与题图拖动缩放/复位及保存重开。

### 4. Retrieval V3 原子模型、聚类推荐与自动化流水线（`pipelines/`）
- **V3 原子模型体系与聚类推荐图谱**：内置 [120 核心原子模型种子](content/retrieval.models.seed.json)（含 20 规范求解目标、34 分类意图与 60 技法标签）；支持分问级 `(question_id, scope)` 等价聚类、中心原型选举、聚类商图与守卫 1-hop 闭包、六册/概念防线与 `preclassify` / `audit-graph` 离线图谱审计。
- **双协议与三层答案隔离**：外部独立交付 `math-bank-retrieval`（兼容 v2/v3）与可选 `math-bank-edges` 推荐边包；正式答案、AI 待审草稿与检索骨架严格分离，数据库内以 gzip 与 compact edges 紧凑存储。
- [pipelines/png2svg/](pipelines/png2svg/README.md)：数学题图 PNG → TikZ → 转曲 SVG 自动闭环（支持多并发、字体字号门禁与视觉复核）。
- [pipelines/retrieval_v2/](pipelines/retrieval_v2/README.md)：新课包 V2/V3 制包流水线（`run_package_v2.py`）、V3 题库外科升级与留出基准工具（`upgrade_bank_v3.py`）及存量题库答案审校工具（`answer_audit_rewrite.py`）。

---

## 五、常用 CLI 与测试命令速查

以下 CLI 均由 `dev-runtime/feichang-math.exe` 提供，所有路径须为绝对路径；验证请在独立目录执行：

```powershell
$exe = 'D:\Lab\1\dev-runtime\feichang-math.exe'

# 1. 课程包制作、校验与三格式预览（详情见 migration/课程制作CLI.md）
& $exe course build --manifest <绝对manifest.json> --assets <绝对assets.json> --output <绝对课程.zip> --revision 1 --require-figure-complexity --require-panel-grid
& $exe course validate <绝对课程.zip>
& $exe course preview <绝对课程.zip> --output <绝对预览目录> --formats html docx pdf

# 2. Retrieval V2/V3 与推荐边校验/审计（离线只读快照须无 WAL/SHM/journal）
& $exe retrieval inspect-snapshot --data-dir <绝对隔离工作区>
& $exe retrieval preclassify --data-dir <绝对隔离工作区> --output <绝对preclassify.json>
& $exe retrieval audit-graph --data-dir <绝对隔离工作区> --output <绝对audit.json>
& $exe retrieval validate --sidecar <绝对retrieval_v2.json> --data-dir <绝对隔离工作区>
& $exe retrieval edges-validate --sidecar <绝对edges.json> --data-dir <绝对隔离工作区>

# 3. 离线空间巡检与维护 dry-run（零写入）
& $exe workspace space-report --data-dir <绝对隔离工作区>
& $exe workspace gc-assets --dry-run --data-dir <绝对隔离工作区>
& $exe workspace compact-db --dry-run --data-dir <绝对隔离工作区>
```

---

## 六、核心文档导航

| 文档 | 内容 |
| --- | --- |
| [AGENTS.md](AGENTS.md) | 开发者与 AI 代理的任务导航、正式库保护边界、内置引擎验收与最小完整测试原则 |
| [开发启动与目录.md](开发启动与目录.md) | 源码开发启动、增量编译、`run-dev.ps1` 与目录职责说明 |
| [数据包协议.md](数据包协议.md) | `math-bank-course` v3 协议、导入预览、整题打印结构、无损去重与独立检索 sidecar 边界 |
| [打印图片规则.md](打印图片规则.md) | Word / PDF / 屏幕预览 / 课堂 HTML 统一图文尺寸、作图区网格规则、局部图带与页尾紧凑规则 |
| [项目AI填写说明.md](项目AI填写说明.md) | 本地 JSON 交换协议、安全边界与八类教材级答案 MathML 范本 |
| [content/README.md](content/README.md) | 内容交换 Schema、教材目录与 120 原子模型种子说明 |
| [migration/README.md](migration/README.md) | 构建、测试、离线依赖（WebView2/PDFium/字体）、WPS 转 PDF 与发行打包指南 |
| [migration/current-status.md](migration/current-status.md) | 当前各模块实现与验证状态总表 |
| [migration/统一导出引擎.md](migration/统一导出引擎.md) | `ExportService` 调用链、打印回归与测试归属 |
| [migration/课程制作CLI.md](migration/课程制作CLI.md) | `course` CLI 完整用法与布局诊断说明 |
| [pipelines/README.md](pipelines/README.md) | 数学图转曲闭环与 Retrieval V2 批处理流水线入口 |
| [docs/README.md](docs/README.md) | V2 全库验收总报告、后端架构审查与优化归档索引 |
