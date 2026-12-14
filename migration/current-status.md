# 当前开发状态与回归入口（2026-12）

本页反映当前 Rust/Tauri 2 主干源码的实际实现与验收状态（早期 2026-10 原型文档中“尚未接线/未启用”均已过时，仅保留作历史记录）。请在仓库根目录双击 [启动斐常有数.cmd](../启动斐常有数.cmd) 启动，仅编译校验使用 `migration/run-dev.ps1 -Build -Check`。

---

## 一、核心模块状态总览

| 模块 | 当前实现 | 最新验证状态与边界 |
| --- | --- | --- |
| **工作区与存储核心**（`crates/core`） | SQLite WAL + 显式事务、**P2-G** `stem_html` 与 `pages` 无损去重及透明还原（`stem.rs`）、**P2-O** `quick_xml` 统一静态 SVG 安全基线（`svg_safety.rs`）、**P1-A** 离线只读快照巡检与维护 CLI（`workspace space-report` / `gc-assets` / `prune-recovery` / `compact-db`）、**P1-B** 资产 SHA-256 实测校验、增量投影与 `check_projection_integrity`、延迟关联分页 | 三包 **726 项 Rust 测试通过 / 0 失败 / 0 警告**；正式题库已完成全量压缩、SVG 化与出版级公式打磨（`2,160` 题、`1,061` 资产、`114` 原稿、`135.63 MiB`、`0` 孤儿、`0` stale）；详细证据见 [T110](../docs/reports/architecture/t110_wave1_report.md)–[T113](../docs/reports/architecture/t113_final_opt_report.md) |
| **课程包与导入/导出** | `math-bank-course` v3 唯一协议；上传目录结构预览、稳定 `source_key` 冲突保留、整库 `course export-library`、压缩原稿 PDF（`gzip9 mtime=0`）还原与完整性校验；256 批量目录加载、连接树复用 | 单测、隔离双次导入与恢复回环通过；原生系统保存对话框与磁盘耗尽属外部边界 |
| **Retrieval V2 与推荐边** | `math-bank-retrieval` v2（63 模型、分问语义与 `taxonomy_intents`、gzip `solution_drafts`）+ `math-bank-edges` v1（库内 compact edges v2 + 反向索引 `10,703 → 41` 行查询）+ SQLite `update_hook` 语义缓存失效 + 证据缓存与分桶 Top-K 召回；三层答案严格隔离 | 全库 2,160 题与 33,699 条推荐边验收落库，见 [全题库 V2 验收总报告](../docs/reports/v2-upgrade/全题库2160题V2升级验收总报告.md)；离线 `validate`/`edges-validate`/`inspect-snapshot` 零写入 |
| **统一导出引擎**（`crates/render`） | 目录、题篮与 `course preview` 共用 `ExportService`；DOCX 原生 OMML + 有界 2 线程并行 SVG 栅格化 + 流式 ZIP；WebView2 原生 PDF + 100ms 取消轮询 + 固定哈希 PDFium 去重/超时校验 + 矢量映射断言；单缓冲离线课堂 HTML；短题共排与 4 视图前缀复用（`-23.51%` 回放） | 隔离三格式导出、双线程 SVG 8/8 像素一致、WPS 隐藏进程真渲染与原生 PDF 逐页校验通过；真实 Microsoft Word 与实体教室触控屏仍为外部边界 |
| **桌面服务与前端**（`crates/desktop` + `frontend`） | Tauri 2.12.6 + React/Vite；`service.ts` 显式携带 `workspaceSession`（P1-C 跨恢复会话绑定）；`tokio::sync::Semaphore` 异步任务排队与原子取消/panic 释放（P1-D）；`dev-runtime/feichang-math.exe` 同时提供桌面窗口与 `course`/`retrieval`/`workspace` CLI | 前端 `npm run check:types`、契约测试及任务排队取消测试通过；日常开发不制作安装包 |
| **固化制作流水线与 Skill** | [pipelines/png2svg](../pipelines/png2svg/README.md)（3 并发 PNG→TikZ/SVG 闭环、`v6_tnr_100cap`）、[pipelines/retrieval_v2](../pipelines/retrieval_v2/README.md)（S0–S7 混合批处理）、`/create-math-data-package`（58/58 单测）与 `/gemini-web`（14/14 MCP 单测） | 离线全套单测与真 XeLaTeX/MuPDF/SVGO/Edge 闭环测试全部通过；在线大模型调用与实机触屏另按需独立验收 |

---

## 二、常用回归检查入口

所有检查均在独立临时工作区执行，严禁指向本地正式题库（若本机存在 `dev-runtime/test-data/workspace`）：

```powershell
# 1. 定向综合检查（按需选 State / Service / Core / Frontend / All；兼容 PowerShell 5.1 与 pwsh）
powershell -NoProfile -ExecutionPolicy Bypass -File migration/check.ps1 -Module All

# 2. Rust 单包 / 全工作区测试（GNU 工具链；新机器首次无本地缓存时去掉 -Offline 或先 cargo fetch --locked）
powershell -NoProfile -ExecutionPolicy Bypass -File migration/build.ps1 -Mode Test -Toolchain gnu -Offline

# 3. 前端类型与逻辑回归（frontend/ 目录）
npm run check:types
npm run check:service
npm run check:state

# 4. 保留的 Python 内容解析与兼容路由测试
python -B -m unittest discover -s tests -v

# 5. Word 实排真渲染（WPS 隐藏独立进程）
powershell -NoProfile -ExecutionPolicy Bypass -File migration/convert-word-to-pdf.ps1 -DocumentPath <绝对docx> -OutputDirectory <独立目录>
```

---

## 三、架构审查与升级归档证据

- [后端全面只读架构审查报告（GPT-6.3-Astra）](../docs/reports/architecture/backend_architecture_review_gpt63_astra.md)
- [全面优化 Wave 1 报告（T110：P1 A–F + P2 I/O）](../docs/reports/architecture/t110_wave1_report.md)
- [全面优化 Wave 2 报告（T111：P2 H/J/K/M/N）](../docs/reports/architecture/t111_wave2_report.md)
- [全面优化 Wave 3 报告（T112：P2 L 排版优化）](../docs/reports/architecture/t112_wave3_report.md)
- [全面优化收官报告（T113：P2-G 题干去重 + 并行栅格 + 异步任务）](../docs/reports/architecture/t113_final_opt_report.md)
- [图片压缩优化审校报告](../docs/reports/architecture/image_opt_plan_review_astra.md)
- [全题库 2,160 题 V2 升级验收总报告](../docs/reports/v2-upgrade/全题库2160题V2升级验收总报告.md)
