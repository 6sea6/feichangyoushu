# 构建、依赖管理与桌面运维指南（`migration/`）

本项目已完成从旧 Python 原型向 **Rust / Tauri 2 + React/Vite** 桌面应用及统一导出引擎的全面迁移。本目录现负责日常源码开发启动、离线构建依赖锁定、WPS 真渲染转 PDF、SVGO `app_safe_p4` 优化及发行安装包制作。

当前各模块落地与验证状态统一见 [当前开发状态](current-status.md)。

---

## 一、现行核心脚本与工具

| 工具 / 目录 | 用途 | 常用入口 |
| --- | --- | --- |
| `setup-dev.ps1` | 协作者克隆后的一键环境检查与初始化（安装 `frontend/node_modules`、探测 MinGW、按需安装工具链及预热 Cargo 缓存） | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\setup-dev.ps1 [-CheckOnly] [-InstallToolchain]` |
| `run-dev.ps1` | 源码开发启动器（增量检查 Rust 后端、启动本机 `127.0.0.1:5173` Vite 前端并打开桌面窗口；根目录 `启动斐常有数.cmd` 与 `start.ps1` 均转发至此） | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\run-dev.ps1 [-Build] [-Check] [-Offline]` |
| `check.ps1` | 定向快速回归（`State` / `Service` / `Core` / `Frontend` / `All`；`frontend/package.json` 的 `check:*` 已直接调用系统 `powershell.exe`） | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\check.ps1 -Module All` |
| `build.ps1` | Rust 工作区离线测试与构建（自动复用 GNU 路径映射 `gnu-linker.rs` 与 `Resolve-MinGWBin`） | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\build.ps1 -Mode Test -Toolchain gnu [-Offline]` |
| `convert-word-to-pdf.ps1`、`word-pdf/` | 隐藏独立 WPS 进程将 DOCX 转为 PDF 并记录源文件 SHA-256 与实际引擎，详见 [word-pdf/README.md](word-pdf/README.md) | `powershell -NoProfile -ExecutionPolicy Bypass -File migration\convert-word-to-pdf.ps1 -DocumentPath <绝对docx> -OutputDirectory <独立目录>` |
| `svg-optimize/optimize-svg.mjs` | 项目统一的 **SVGO `app_safe_p4`** 矢量路径优化器（优先使用 `--svgo-module`、`MATH_BANK_SVGO_MODULE`、`svgo` 包或仓库相对 `node_modules`） | 由 `node` 调用 |
| `check-print-layout.py`、`baseline/print-layout/` | 14 题样卷打印预测 vs WPS 实排页码自动对账脚本与基线 | `python migration/check-print-layout.py <独立空输出目录> --generate` |
| `fetch-webview2.ps1` | 按锁定 URL、大小、SHA-256 与微软签名下载离线 WebView2 安装器至 `vendor/webview2/` | `migration/fetch-webview2.ps1 -Mode Download -VerifySignature` |
| `build-personal-installer.ps1`、`build-test-installer.ps1`、`test-install.ps1` | 仅在用户明确授权发行打包时制作或验收 Windows 离线 NSIS 安装包，受 `release-gates.json` 门禁约束 | 详见 [个人版执行方案.md](个人版执行方案.md) |

---

## 二、现行专题文档

- [当前开发状态与回归入口](current-status.md)：全模块当前状态、测试数与定向检查命令。
- [统一导出引擎](统一导出引擎.md)：目录、题篮与制作预览共用的 Rust `ExportService` 调用链、打印回归与测试映射。
- [Rust 课程制作 CLI](课程制作CLI.md)：`feichang-math.exe course`、`retrieval` 与 `workspace` CLI 契约与诊断参数。
- [WPS 转 PDF 验收说明](word-pdf/README.md)：隐藏进程转换边界与实排核验规则。
- **锁定离线资产清单**：[font-assets.md](font-assets.md)（Noto Serif SC / Liberation Serif / STIX Two Math）、[pdfium-assets.md](pdfium-assets.md)（PDFium 151.0.7881.0，固定目录 SHA-256 校验与防写锁句柄）、[webview2-installer.md](webview2-installer.md)、[installer-tools.md](installer-tools.md)、[dependency-inventory.md](dependency-inventory.md)。

---

## 三、开发与构建约定

1. **工具链与锁文件**：本机开发采用 Rust 1.94.0 GNU（MinGW-w64，可通过 `MATH_BANK_MINGW_BIN` 指定 `bin` 目录；在 `rustup 1.29+` 下手工执行 Cargo 请通过 `rustup.exe run 1.94.0-x86_64-pc-windows-gnu cargo ...`）、Node.js 20+ 与 Tauri 2.12.6（`Cargo.lock` 与 `frontend/package-lock.json` 锁定版本，Tauri 内部 crate 须成组升级；制作发行包前核对 `.build/installer-tools` 中的打包 CLI 版本与 `release-gates.json`）。
2. **缓存与临时目录**：Cargo 增量缓存按需生成于 `.build/cargo-gnu`，日常可安全清空并在下次修改 Rust 时自动重建；验证与导出临时目录优先置于仓库外的独立临时目录或 `.gitignore` 忽略的 `qa/` 子目录，不触碰本地正式工作区（如本机存在 `dev-runtime/test-data/workspace`）。
3. **验证边界原则**：结构测试通过、构建零警告或 PDF 原生输出正常均不能互相替代；DOCX 实排须经 WPS 隐藏进程转换逐页目检（且不将 WPS 表述为 Microsoft Word 验收），离线干净机安装与实机触屏另属独立验收范围。

---

## 四、历史迁移文档索引（2026-10 归档，仅供参考）

以下文件记录了早期从 Python 原型向 Rust/Tauri 迁移期间的阶段调研与设计基线，其中的“未完成/未启用”状态已由现行主干取代，请勿作为当前实现依据：

- 迁移过程日志：`progress-20261024.md`、`progress-20261025.md`、`progress-20261027.md`、`progress-20261028.md`、`兼容矩阵.md`、`course-core-plan.md`、`learning-business.md`、`test-installation.md`
- 早期校验与字体调研：`archive-validation.md`、`backup-validation.md`、`font-probe.md`、`bundled-font-probe.md`、`font-docx.md`、`font-gap-analysis.md`、`baseline/README.md`
- 专项方案与研究：`个人版执行方案.md`、`错题类题推荐方案.md`、`research/`（2026-10-28 排版方案调研）
- 最新 2026-12 架构审查与 V2 升级终期报告已统一归档至 [docs/README.md](../docs/README.md)。
