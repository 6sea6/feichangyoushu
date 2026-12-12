# T110 Wave 1 验收

2026-12-12 在 Windows 开发环境完成。以审查报告 T109 为依据，未制作安装包。

| 项目 | 实现和验收 |
| --- | --- |
| A | 五个 CLI 入口统一调用离线快照。对原始静态副本运行 space-report、gc-assets、prune-recovery --keep 0、replace-assets、optimize-assets，每次 1,182 个目录项、库哈希、mtime 和 revision 52 均不变，未生成 SQLite 旁文件。逐个加入 -wal、-shm、-journal 后 space-report 均拒绝，退出码 1。 |
| B | 按实际读取字节校验 SHA-256，再按摘要、扩展名和验证器版本复用格式检查。等长 SVG 内容变更拒绝，重复读取命中，保留 nosniff 和缓存头。 |
| C | 前端自动携带 workspaceSession，旧请求可省略。选路径期间释放会话锁，逐文件保护读取至发布。通过真实恢复切换会话测试，旧会话发布回调执行 0 次，批量错误只列出已完成的首份。未操作原生保存对话框。 |
| D | 保存和取消用同一互斥边界。构造按题检查，排版分阶段检查。任务进度在内存推送，阶段变化、两秒检查点及终态持久化。2,000 个同阶段毫秒样本不触发写入。缺失任务记录导致终态写入失败时，返回值保留 saved_path 并附 task_history_warning，前端监听告警。取消测试覆盖临界区入口，未模拟磁盘耗尽。 |
| E | 在隔离库按目标逐项比对完整入边，2,160 个目标共 10,703 行，含 436 个无入边目标和 11 种目标范围。最大 41 行。EXPLAIN 命中 sqlite_autoindex_recommendation_edge_bindings_1 与 edge_reverse_reject。合成测试补充同目标多摘要及不同范围。 |
| F | 工作区连接的 SQLite 更新钩子递增业务版本，保留 data_version、写事务绕过及素材校验。只在缺少非空 pages 时读取 stem_html，共享 Arc 画像。任务创建和更新后缓存指针相同，题目写入及回滚后重建。隔离库备注修改前后推荐一致，等长资产变更、题干实改均 stale，恢复库 usable。 |
| I | 先分页 ID 后取 JSON，越界直接返回。深页、章节、章节加题型、关键词、递归课程节点、知识标签和越界七组卡片，连同五组推荐，与旧实现序列化结果逐字节相同。组合结果 SHA-256 为 b9d06e1b50a51081c9bf3c0b5814c9ac670c3e45e1ab173e374c502e94543318。 |
| O | core 统一 XML 和 CSS 安全校验，编辑、课程及打印复用。覆盖 150 个平铺 path、双根、超深嵌套、脚本、外部引用、危险 URL、DTD、根外文本和 CDATA、打印缺字体。 |

## 综合验证

- 通过 Invoke-GnuWorkspace 运行三个包的 cargo test --locked --offline。共 74 组，713 通过、0 失败、18 个预设忽略，编译警告 0。独立副本验收另计。
- migration/run-dev.ps1 -Build -Check 无错误和警告，PendingRestart 为 False。前端 npm run check:types 和 command-contract.test.mjs 通过。
- F 盘隔离副本使用原生图片和 PDF 验证器创建、校验并恢复备份。2,160 道题逐题相同，baskets、snapshots、mistakes、settings 四表逐行相同。验收临时脚本与副本已清理。
- 正式 bank.sqlite3 的 SHA-256 前后均为 3a5087326d46d9ae2c2ba33fec81bb94d9c7dc7ae2742a4b281b803b29619655。正式库、原始副本和恢复库的 1,061 个素材文件名和逐文件 SHA-256 全部一致。

## 修改文件

- Cargo.toml
- crates/core/src/lib.rs
- crates/core/src/workspace.rs
- crates/core/src/projection.rs
- crates/core/src/question_edit.rs
- crates/core/src/svg_safety.rs
- crates/core/src/retrieval.rs
- crates/core/src/retrieval/cache.rs
- crates/core/src/retrieval/edges.rs
- crates/core/src/taxonomy_workflow.rs
- crates/desktop/src/workspace_cli.rs
- crates/desktop/src/course_files.rs
- crates/desktop/src/export_service.rs
- crates/desktop/src/tasks.rs
- crates/desktop/src/content_commands.rs
- crates/render/src/adapter.rs
- crates/render/src/course_assets.rs
- crates/render/src/layout_engine.rs
- crates/render/src/page_fit.rs
- crates/render/src/svg.rs
- frontend/src/DesktopTasks.tsx
- frontend/src/service.ts
- frontend/src/shared/types.ts
