# T113 收尾验收 · 2026-12-12

## 存储与恢复

- 非空页数组且每页 html 均为字符串时才重建。仅字节相等才省略 stem_html，缺失或 null 时按有效页还原。异文、空页和异常页原样保留。migration/baseline/capture.py 只写合成题，未发现需适配的 Python 直读。
- 隔离库 workspace compact-db 干跑 2,160 行，首次处理 2,160 行，55,865,344 → 52,527,104 字节，节省 3,338,240 字节（3.18 MiB）。第二次处理 0 行，节省 0 字节，revision 保持 53，两次 integrity_check 均为 ok。
- 旧程序对完整副本创建备份 96,310,799 字节，新程序对压缩副本创建备份 96,192,626 字节。另跑 verify_compact_backups，两个包均经新版 NativeCourseValidator、ValidatedBackup 和 backup_restore 恢复。两轮 question_get 各 2,160/2,160 与原库副本完整 JSON 加行 ID 相等。两轮画像、草稿分别各 2,160，stale 均为 0。每隔 200 题取一题，11 组推荐完整结果一致。未用旧二进制恢复新包。

## 导出与调度

- DOCX 按内容与字体摘要合并已加载 SVG，至少两项未命中时由当前线程和一个作用域线程转换，按摘要顺序回填缓存。单测 4 引用 3 唯一，冷缓存 3 次未命中、热缓存 3 次命中，PNG 与串行字节一致，取消中断通过。
- 隔离库 retrieval preview --teacher 导出题号 1–6。旧串行与新版并行 DOCX 20 个部件中仅 docProps/core.xml 生成器版本变化，8/8 PNG 的 SHA-256 一致。原生 PDF、后台 WPS 实排 PDF 各 3 页，PyMuPDF 144 dpi 逐页像素哈希全部相同。HTML 仅随机文档 ID 和生成器版本不同。范围为该教师卷，未做 Microsoft Word 验收。
- Tokio Semaphore 两许可，Notify 唤醒取消，异步排队期间不占用阻塞线程。四任务单测覆盖两许可占满、排队取消不进回调、panic 释放及后续唤醒。

## 构建与边界

- Invoke-GnuWorkspace 下 cargo test --locked --offline --workspace -j 5 --no-fail-fast，726 通过、0 失败、19 忽略、零警告。另跑上述恢复验收 1 项通过。npm run check:types、command-contract.test.mjs（1/1）通过。
- 首次构建发现清理守卫捕获警告，显式移交完整守卫后全测及最终 migration/run-dev.ps1 -Build -Check 零警告，dev-runtime/feichang-math.exe 已更新，PendingRestart=False。
- 正式库未执行迁移。bank.sqlite3 SHA-256 前后均为 3a5087326d46d9ae2c2ba33fec81bb94d9c7dc7ae2742a4b281b803b29619655，1,061 个资产前后 SHA-256 集合差异为 0。

## 文件

- crates/core/src 下 stem.rs、lib.rs、workspace.rs、question_record.rs、question_edit.rs、course_import.rs、course_merge.rs、content_exchange.rs、taxonomy_workflow.rs、retrieval.rs、retrieval/cache.rs、backup_restore.rs、backup_validation.rs、asset_maintenance.rs。
- crates/desktop 下 Cargo.toml、src/export_service.rs、src/tasks.rs、src/import_profile_tests.rs，根目录 Cargo.lock。
自动审批拒绝直接递归删除，已改为将 F 盘 t113_verify 送入回收站，原路径确认不存在。
