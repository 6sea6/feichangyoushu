# v1 备份暂存区只读完整性校验原型

日期：2026-10-24。范围仅为 Rust core 校验器，不是完整恢复流程，不启用正式导入或恢复，不读取正式 `data`。

## API 与只读边界

`math_bank_core::backup_validation::validate_staged_v1(stage: &Path, limits: &BackupValidationLimits) -> Result<BackupValidationSummary, BackupValidationError>`。

调用者显式传入已安全解压的独立绝对暂存目录。此 API 不解 ZIP、不切换目录、不修复记录、不建立投影、不修改数据库、素材或原稿。只允许 `manifest.json`、`bank.sqlite3` 及可选的平面 `assets`、`originals` 目录；拒绝重解析点、链接、越界路径与意外文件。SQLite 使用只读 `mode=ro&immutable=1` 连接、`trusted_schema=OFF`、`query_only=ON` 及 `quick_check`；暂存区必须先完成提取且无活动写者，不能将 `immutable` 用于正在变化的数据库。

所有 manifest、基础记录 payload 使用 `strict_json` 读取；拒绝重复键（包括转义等价键）、无效 UTF-8、非有限数、超深或尾随输入。未知字段与原数字保留在原数据库中，不做重写；返回的 manifest 同样保留未知字段。`settings` payload 可为任意合法 JSON，包括 `null`。

## 旧 v1 行为核对与差异

对照来源为 `backend/main.py` 的 `backup_archive` / 备份恢复段、`backend/storage.py` 表定义、`backend/originals.py`、`backend/question_content.py`、`backend/package_import.py` 及相关原稿/备份测试，未启动旧服务。

- 旧备份包含 SQLite Backup API 取得的数据库、`manifest.json`、素材与 `originals/*.pdf.gz`；manifest 的格式为 `math-bank-backup`、版本为整数 `1`。旧恢复只检查 format，漏检 version；新校验明确拒绝非整数 `1`。
- 标准基础表为 `questions`、`baskets`、`snapshots`、`mistakes`、`jobs`、`settings`；`datasets` 为已确认历史可选表。缺少 `datasets` 返回 `legacy_without_datasets=true`，不自动补表。
- 按当前标准核对列名、类型、NOT NULL、主键、唯一约束及 `mistakes.question_id -> questions.id` 外键；拒绝触发器、视图、额外表、默认值、生成列、意外唯一约束及执行型 schema。已知基础表上的普通非唯一索引可读取；索引必须仅引用真实基础列，不能为表达式或 partial 索引，普通索引 collation 仅允许内置 `BINARY`、`NOCASE`、`RTRIM`；隐式 UNIQUE/PK 索引必须为旧版默认 `BINARY`。重建投影不是放宽备份 schema 的理由。
- `backend/storage.py` 七条旧版建表语句均不含 SQL 注释、`CHECK`、`COLLATE`、`CONFLICT`、`DEFERRABLE`、`INITIALLY`、`STRICT`、`WITHOUT`、`MATCH`。表 DDL 有界拒绝这些非旧版语法和 SQL 注释，避免仅查 PRAGMA 漏掉列 collation 或注释拆开的函数约束；SQL 关键词/类型的大小写与普通空白差异仍兼容。不实现通用 SQL 解析器，不承诺任意手工修改过的 schema 可恢复。
- 旧版删除题目不清理历史题篮/快照；删除题篮不删除其快照。因此缺失题目引用的题篮、冻结已删除题目的快照、指向已删除题篮的快照仅给 warning，保留原字节，不清除记录。错题为真实外键关系，悬空错题拒绝。
- 素材校验文件名中的小写 SHA256 与真实字节，不改变批准素材。已关联原稿通过流式 `verify_original` 校验安全路径、gzip、解压大小、原始 SHA256、PDF 头和课程课时关联；未关联但完整的历史 gzip 原稿保留并警告，同样进入后续原生 PDF 校验清单。原始 PDF 字节不重写。
- 旧恢复还调用原生 PDF 解析与公共题干/打印结构校验；这两部分不能被本校验器的完整性通过替代。旧恢复直接复制数据库并合并文件的切换方式不在本 API 内复制。

## 新增可调资源边界

以下是本原型新增的默认资源策略，不声称旧 v1 已有这些全部限制。调用者可通过 `BackupValidationLimits` 显式调整；summary 返回实际使用的限制和 `limits_are_new_resource_boundaries=true`。

| 边界 | 默认值 |
|---|---:|
| manifest | 1 MiB |
| 单 payload | 64 MiB |
| 数据库、单文件、暂存文件累计 | 各 4 GiB |
| 单原稿解压、原稿解压累计 | 各 4 GiB |
| 基础表累计记录 | 1,000,000 |
| 文件总数 | 100,000 |

已知原稿在解压前检查声明大小与累计预算，读取时仍校验实际大小；未关联原稿采用剩余预算流式解压、计数和哈希，不依赖 ZIP 元数据或一次性分配原稿 Vec。

## 定向测试与未完成门禁

命令（GNU 1.94.0，固定 Cargo.lock，离线依赖缓存）：

```powershell
$env:PATH='C:\mingw64\bin;'+$env:PATH
$env:CARGO_TARGET_DIR='C:\codex_tmp\math-bank-rust-gnu'
rustup.exe run 1.94.0-x86_64-pc-windows-gnu cargo test -p math-bank-core --test backup_validation --locked --offline
```

初始 6 个定向测试通过，覆盖七/六表、普通索引、危险 schema、严格 JSON、稳定列引用、历史警告、素材 SHA、原稿损坏/缺失/大小/摘要/课时关系、资源边界、中文空格 `#` 路径及校验前后全部文件 SHA 不变/无 SQLite sidecar。

额外 schema 复核先复现了列/唯一约束 `COLLATE NOCASE` 与 `CHECK/**/(json_valid(payload))` 绕过检查的同源问题，新增回归实测失败后，按上述旧 DDL 边界统一修正。最终 7 个测试通过（6 个原行为测试加 1 组 schema 回归），普通显式索引的 `BINARY`/`NOCASE`/`RTRIM` 仍被接受，SQL 关键词/类型大小写与空白变化也被接受。该有限覆盖不等同于任意 SQLite schema 模糊测试或完整恢复验收。

`BackupValidationSummary` 始终返回 `restore_ready=false`，并列出 `assets_requiring_format_validation`、`originals_requiring_pdf_validation` 及 `requires_question_content_semantic_validation=true`。仍必须完成：

1. 图片真实解码、SVG 允许列表与引用安全校验；素材 SHA 正确并不证明图片可读或内容安全。
2. 公共 HTML/MathML、课堂页图形 ID、`print_layout` 与素材引用的完整语义校验，包括冻结快照。
3. render 层按固定 PDFium DLL 在专用线程校验所有原稿可读、非加密且至少一页；测试刻意包含仅有 `%PDF-` 头的无效 PDF，证明完整性通过不能当作原生可读性通过。
4. 暂停写入/关闭连接、可恢复目录切换、恢复日志和启动中断恢复；升级/故障注入及真实旧版备份端到端往返尚未由此原型完成。

未运行全库恢复、全量重导出或安装验收，未声称正式恢复已可用。
