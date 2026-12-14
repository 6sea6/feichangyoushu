# 协作开发指南

本文档面向参与 **斐常有数** 开发的协作者，说明 Git 分支与 PR 流程、新机器从零初始化步骤、工程规范以及提交前的最小完整验证方式。所有命令均默认在**仓库根目录**下执行。

---

## 一、Git 协作与分支流程

### 1. 远端仓库约定

- `origin`：你自己的 Fork 仓库（或具备写入权限的协作者远端）。
- `upstream`：项目主仓库（`https://github.com/6sea6/feichangyoushu.git`）。
- **禁止直接向 `main` 分支推送代码或执行强推（`git push --force`）**，所有变更统一通过独立开发分支提交 Pull Request 合入 `main`。

### 2. 分支命名规范

| 前缀 | 用途 | 示例 |
| --- | --- | --- |
| `feat/` | 新增功能或扩展能力 | `feat/basket-export-options` |
| `fix/` | 修复缺陷或排版问题 | `fix/docx-option-alignment` |
| `docs/` | 新增或更新文档 | `docs/collaboration-workflow` |
| `refactor/` | 不改变外部行为的代码重构 | `refactor/export-layout-helper` |
| `chore/` | 构建脚本、CI 或工程配置维护 | `chore/check-script-env` |

### 3. 标准开发闭环（Fork + PR）

1. **同步上游 `main` 并创建开发分支**：
   ```powershell
   git checkout main
   git fetch upstream
   git merge upstream/main
   git push origin main
   git checkout -b feat/<模块-简述>
   ```
2. **开发与局部验证**：在开发分支完成修改并按第四节验证矩阵执行检查。
3. **精准暂存并提交**：
   - 先运行 `git status` 检查改动文件，**禁止使用 `git add .` 或 `git add -A`**，按文件路径逐一暂存：
   ```powershell
   git add <修改的文件1> <修改的文件2>
   git commit -m "简明中文说明本次改动内容"
   ```
4. **推送至 `origin` 并发起 PR**：
   ```powershell
   git push -u origin feat/<模块-简述>
   ```
   随后在 GitHub 上发起 **Pull Request**（`base` 选主仓库 `main`，`compare` 选你推送的分支），按 `.github/pull_request_template.md` 填写变更说明与验证结果。

---

## 二、新协作者首次环境搭建（从零跑通）

### 1. 环境依赖

| 组件 | 要求 | 说明 |
| --- | --- | --- |
| **操作系统** | Windows 10 / 11 x64 | 桌面端、WebView2、PDFium 与 WPS 验收均针对 Windows x64 |
| **Git** | 2.x | 建议开启长路径与 UTF-8 输出支持 |
| **Node.js** | 20+（含 `node.exe`、`npm.cmd`） | 用于前端构建、类型检查、Node 测试与 SVGO 工具 |
| **Rustup & 工具链** | `1.94.0-x86_64-pc-windows-gnu` | 与 [rust-toolchain.toml](rust-toolchain.toml) 保持一致，运行 `rustup toolchain install 1.94.0-x86_64-pc-windows-gnu --profile minimal` |
| **MinGW-w64** | `x86_64-w64-mingw32-gcc.exe` 与 `gcc.exe` | [migration/gnu-workspace.ps1](migration/gnu-workspace.ps1) 自动按显式 `-MinGWBin`、`MATH_BANK_MINGW_BIN`、`PATH` 与常见安装目录（`C:\mingw64\bin`、`C:\msys64\...`、Scoop、WinGet）定位，并通过 `subst` 映射临时盘符规避中文路径链接问题 |
| **PowerShell** | Windows PowerShell 5.1（系统自带）或 PowerShell 7（`pwsh`） | `migration/*.ps1` 与 `frontend/package.json` 中的 `check:*` 脚本均直接兼容系统自带 `powershell.exe`，无需额外安装 `pwsh` |
| **Python（可选）** | 3.12+ | 仅运行 `tests/` 兼容测试、`tools/word-template/`、`migration/check-print-layout.py` 或 `pipelines/` 时需要；桌面端与统一导出引擎运行不依赖 Python |
| **WPS Office（可选）** | 本机桌面版（自动适配 64 位 / 32 位 COM `KWPS.Application`） | 仅修改 Word（DOCX）排版规则并执行隐藏真渲染验收时需要 |

> **Python 虚拟环境规范**：如需运行 Python 脚本，请在仓库根目录创建并使用隔离的 `.venv`，不要把依赖装入全局 Python：
> ```powershell
> python -m venv .venv
> .venv\Scripts\python.exe -m pip install -r requirements-dev.txt
> ```

### 2. 首次克隆初始化步骤

按以下顺序完成首次初始化（也可先用 `-CheckOnly` 只读检查缺项）：

1. **一键初始化环境（推荐）**：
   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File migration\setup-dev.ps1
   ```
   - 如本机尚未安装锁定 Rust GNU 工具链，追加 `-InstallToolchain` 自动安装 `1.94.0-x86_64-pc-windows-gnu`；
   - 若只想查看当前机器哪些依赖未就绪、不改动任何文件，执行：
     ```powershell
     powershell -NoProfile -ExecutionPolicy Bypass -File migration\setup-dev.ps1 -CheckOnly
     ```
2. **如需分步手工初始化**：
   - 安装前端锁定依赖（不改动 `frontend/package-lock.json`）：`npm --prefix frontend ci`
   - 安装并预热 Rust 锁定工具链与 Cargo 缓存：
     ```powershell
     rustup toolchain install 1.94.0-x86_64-pc-windows-gnu --profile minimal
     rustup.exe run 1.94.0-x86_64-pc-windows-gnu cargo fetch --locked
     ```
     > **说明**：在 `rustup 1.29+` 下，直接运行裸 `cargo` 会因 [rust-toolchain.toml](rust-toolchain.toml) 中的 `channel` 带 target 三元组而报错；手工执行 Cargo 命令请统一通过 `rustup.exe run 1.94.0-x86_64-pc-windows-gnu cargo ...` 调用。此外，[migration/run-dev.ps1](migration/run-dev.ps1)、[migration/check.ps1](migration/check.ps1) 和 [migration/build-personal-installer.ps1](migration/build-personal-installer.ps1) 现已支持在首次缺少本地缓存时自动执行 `cargo fetch --locked`（仅当显式传入 `-Offline` 时严格拒绝联网）。
3. **运行开发环境自检**：
   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File migration\preflight.ps1 -Toolchain gnu
   ```
4. **启动开发版本**：
   - **完整桌面开发版（推荐）**：直接运行根目录 [启动斐常有数.cmd](启动斐常有数.cmd) 或：
     ```powershell
     powershell -NoProfile -ExecutionPolicy Bypass -File migration\run-dev.ps1
     ```
     脚本会自动增量编译 Rust 后端至 `dev-runtime/feichang-math.exe`，并拉起仅监听 `127.0.0.1:5173` 的 Vite 前端实时加载。前端修改保存即热更新；修改 Rust 后需关闭开发窗口再重新启动。
   - **仅启动前端 UI（不含后端）**：
     ```powershell
     npm --prefix frontend run dev
     ```
     只启动普通 Vite 服务用于纯界面调试，不加载 Rust 后端及桌面端配置。

> **常用可选环境变量**（未设置时均使用可移植默认值或自动探测，无需修改脚本源码）：
> - `MATH_BANK_MINGW_BIN`：指定包含 `x86_64-w64-mingw32-gcc.exe` 的 MinGW `bin` 目录。
> - `MATH_BANK_SVGO_MODULE`：指定 `svgo-node.js` 路径（供 `migration/svg-optimize/optimize-svg.mjs` 使用）。
> - `PNG2SVG_SCRATCH`：指定 `pipelines/png2svg` 的临时根目录（默认 `<repo>/qa/png2svg_scratch`）。
> - `GEMINI_WEB_MCP_ROOT` / `GEMINI_WEB_MCP_PYTHON` / `GEMINI_MCP_PROXY`：配置本地 `gemini-web-mcp` 目录、虚拟环境 Python 及按需代理地址。
> - `MATH_BANK_SOURCE_HTML`：覆盖历史 Python 兼容服务 `backend/main.py` 的默认导入 HTML 路径。

### 3. 随仓资产与本地忽略目录说明

- **随仓库分发的离线资产**：字体（`crates/desktop/resources/fonts/`）、PDFium（`crates/desktop/resources/pdfium/`）、WebView2Loader（`crates/desktop/resources/webview2-loader/`）已直接包含在仓库中，无需手工下载。仅在明确需要制作发行安装包时，才按 [migration/webview2-installer.md](migration/webview2-installer.md) 获取微软离线 WebView2 安装器。
- **不入库的本地目录（见 [.gitignore](.gitignore)）**：`dev-runtime/`、`.build/`、`qa/`、`data/`、`.venv/`、`frontend/node_modules/`、`content/inbox/`、`content/outbox/` 均被 Git 忽略。新克隆环境首次启动使用空白本地工作区。
- **正式题库保护**：若你本机额外部署了正式题库副本（通常位于 `dev-runtime/test-data/workspace`），任何自动测试、试导入、CLI 演练或排版验证都必须在新建的独立临时目录中进行，严禁对正式工作区做破坏性写入。

---

## 三、协作开发规范与工程红线

1. **代码注释与文档规范**
   - 新增或修改的代码注释、Git 提交信息统一使用中文；不要无故重写无关文件的原有注释。
   - 当改动涉及命令入口、数据协议、排版规则或目录结构时，必须同步更新对应现行文档（如 [README.md](README.md)、[数据包协议.md](数据包协议.md)、[打印图片规则.md](打印图片规则.md)、[migration/current-status.md](migration/current-status.md) 等）。
   - **严禁在代码、脚本或文档中硬编码个人盘符或本机私有绝对路径**（例如个人用户名目录、私有磁盘盘符）；统一使用仓库相对路径、`Join-Path (Get-Location) ...` 或明确的 `<绝对路径>` / `<独立输出目录>` 占位符。
2. **锁文件与版本纪律**
   - `Cargo.lock`、`frontend/package-lock.json`、`rust-toolchain.toml`、`migration/*.json` 未经协作者讨论不得顺手升级；确需升级依赖时须在 PR 说明原因，且 Tauri 相关 crate 须成组升级。
   - 日常开发不制作安装包、不修改发行版本号；仅明确要发版时才执行安装器流程。
3. **排版与导出公共算法纪律**
   - 排版问题必须修复公共布局算法，**严禁按题号、题目 ID、文件名或样张内容添加专用分支**。
   - 目录导出、组卷题篮与制作预览 `course preview` 共用的规则须同步生效并保持输出一致。
4. **历史归档只读边界**
   - `docs/reports/`、`migration/research/`、`migration/progress-*.md` 及 [migration/README.md](migration/README.md) 第四节列出的 2026-10 历史迁移文档属于阶段档案，请保留原貌，不要将其中过时状态当作现行规范。
5. **严禁提交到仓库的内容**
   - 个人或正式题库数据（`*.sqlite` / `*.db` 及 `-wal`/`-shm` 伴生文件）、本地导出成果、`.env` 与签名证书密钥（`*.pfx` / `*.p12` / `*.key` / `*.pem`）、`qa/` 临时验收产物、`.build/` 与 `dev-runtime/` 构建产物。

---

## 四、提交前最小完整验证矩阵

根据本次 PR 实际涉及的模块选择最小完整集合，**不要求每次小改动都全库重跑**；所有验证必须使用独立临时目录。

| 改动范围 | 必跑验证命令（仓库根目录执行） | 补充说明 |
| --- | --- | --- |
| **前端代码（`frontend/`）** | `npm --prefix frontend run check:types`<br>`npm --prefix frontend run check:state`<br>`npm --prefix frontend run check:service`<br>`powershell -NoProfile -ExecutionPolicy Bypass -File migration\check.ps1 -Module Frontend` | `frontend/package.json` 的 `check:*` 已统一使用系统自带 `powershell.exe`，在 Windows PowerShell 5.1 下可直接运行 |
| **Rust 核心 / 存储 / 协议（`crates/core`）** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\check.ps1 -Module Core`<br>或全量测试：`powershell -NoProfile -ExecutionPolicy Bypass -File migration\build.ps1 -Mode Test -Toolchain gnu -Offline` | 未传 `-Offline` 时首次缺少缓存会自动 `cargo fetch --locked`；手动运行 Cargo 须带 `rustup.exe run 1.94.0-x86_64-pc-windows-gnu` |
| **桌面后端（`crates/desktop`）** | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\run-dev.ps1 -Build -Check`<br>及 `powershell -NoProfile -ExecutionPolicy Bypass -File migration\build.ps1 -Mode Test -Toolchain gnu -Offline` | 验证后端增量编译无错误且与桌面接口契约一致 |
| **排版与导出（`crates/render` 等）** | 上述 Rust 测试 + 通过正常导出入口（目录 / 题篮 / `course preview`）生成成果 +<br>`powershell -NoProfile -ExecutionPolicy Bypass -File migration\convert-word-to-pdf.ps1 -DocumentPath <绝对docx> -OutputDirectory <独立空目录>` | 须实际打开生成的 PDF / HTML 核对图文位置、间距与分页；WPS 转换结果不可冒充 Microsoft Word 验收 |
| **Python 兼容脚本 / 流水线（`backend/` / `tests/` / `pipelines/`）** | `.venv\Scripts\python.exe -B -m unittest discover -s tests -v` | 若改动 `pipelines/png2svg/`，额外运行 `test_png2svg_loop_offline.py` |
| **仅文档改动（`*.md`）** | 核对文档内相对链接均有效、命令与现行脚本参数一致、无本机私有路径 | 不涉及代码时不强制跑构建测试 |
