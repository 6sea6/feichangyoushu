# Rust 数据核心原型

此 crate 不依赖 Tauri，不读取环境变量，不在模块加载时创建数据库。调用者须以绝对路径构造 `WorkspaceConfig`，再显式调用 `Workspace::open`。测试通过 `tempfile` 创建独立工作区，不访问正式 `data`。

当前功能状态和检查命令统一见 [当前开发状态](../../migration/current-status.md)。工作区恢复与桌面写请求现已增加会话门闩，详见 [六项改进验收](../../qa/workspace-state-20261029/README.md)。下文原型接口与兼容门槛是早期迁移记录，其中“尚未实现/未启用”不代表当前源码。

2026-10-29：课程数据导入只按本包的 `source_key` 读取需要比较的题目正文，目录变化读取轻量投影；已完整检查且不可变的数据包可复用结构校验结果。题库数据包导出保留发布前对真实 ZIP 的完整校验，合并重复清单校验，按块写入清单及带大小、哈希校验的原稿。导入前备份、冲突基线、回滚及素材检查保持有效。测量方法、结果与未测范围见 [数据传输性能验收](../../qa/transfer-performance-20261029/README.md)。

2026-10-26：题目标题字段已退出当前数据模型、搜索、编辑、填写和课程字段合并。工作区打开及备份/恢复副本通过 `question_record` 清理旧题和快照中的该字段，必要时先保留原题号及历史目录。课程、目录、原稿和试卷名称保留；旧 v2 题目标题仅作为兼容输入丢弃。

## 已实现的内部接口

- 沿用 `questions/baskets/snapshots/mistakes/jobs/settings/datasets` 七张基础表，不把题目 payload 反序列化成丢弃未知字段的固定结构。
- 有界为单连接，启用 SQLite WAL、外键、60 秒 busy timeout；同一实例的读取与写入受锁保护。写入及投影更新使用同一 `BEGIN IMMEDIATE` 事务。
- 可重建普通投影表提供类别、章、课时、题型、难度、搜索文字及知识点/方法关系；不创建触发器或视图。初次读取旧数据库或投影版本/计数不一致时重建。外部程序绕过核心、等量修改数据库不在支持范围；恢复流程必须显式重建投影。
- `questions_list` 在 SQLite 过滤、统计及分页，只反序列化当前页 payload。保持 ID 倒序、每页默认 16 条、页容量 1 至 100、精确标签、AND 子串、题号快捷查询和大小写折叠。`source_order` 当前记录旧列表的 ID 顺序；课程目录顺序及聚合缓存尚未迁移。
- `metadata` 读取投影与基础表 COUNT，不解析全库题目正文。
- `learning` 实现题篮、冻结快照、错题与复习记录，保留JSON未知字段；每个修改与工作区修订号同事务，删除题目/题篮不改旧冻结快照。题篮旧孤立题引用按旧语义保留，不静默清除个人历史。
- `recommendations_list` 通过知识点关系索引选候选，沿用旧评分/排序/题干去重/难度分组；`question_delete` 同事务删关联错题和查询投影，保留历史快照。
- `question_update/questions_update` 强制 `expected_revision`，支持元数据字段 `group/chapter/lesson/notes/knowledge/methods/difficulty`。批次任意冲突、非法字段或投影错误均回滚正文、关系表和工作区修订号。正文、答案、审核及公式编辑的迁移状态以最新进度和源码为准。
- `question_insert` 是供独立测试和后续迁移使用的内部存储原语，只做记录结构校验；尚未实现完整 HTML、公式、图片引用及发布协议校验，不应直接暴露为桌面新增题目入口。
- `backup_base_database` 使用 SQLite Backup API 生成一致性数据库，移除可重建投影，关闭连接后以不覆盖方式发布文件；此方法尚不是 v1 ZIP 工作区备份/恢复功能。
- `archive::extract_to_new_directory` 在独立新目录流式解包，输入只读、实际字节计数、原始重复名/Windows路径/ZIP64边界预检，专用Read+Seek适配器防止ZIP库回退到未预检中央目录。API和新增资源边界见 `migration/archive-validation.md`。
- `backup_validation::validate_staged_v1` 只读校验已暂存的旧v1基础库、素材/原稿哈希及历史引用，保留合法旧孤立记录为警告；没有重建投影或切换工作区，结果明确尚不能恢复。API和未完成门禁见 `migration/backup-validation.md`。

## 必须继续完成的兼容门槛

课程导入尚未启用。课程摘要与填写预览摘要使用不同的 Python JSON 规则，不能使用 `serde_json::to_vec` 互相替代。折叠搜索从旧 Python 3.12.6 的 Unicode 15.0.0 行为生成全部 1530 个非恒等码位映射，锁定在 `src/casefold_data.rs`，不依赖另一版本的 Unicode casefold crate。`tools/generate_casefold.py --patch` 只使用 Python 标准库生成资源补丁，拒绝不同 Unicode 版本；发行程序不运行该脚本。测试逐一比较所有 Unicode 标量值，包括全部映射和未映射字符恒等行为，并校验基准 fixture SHA256。Python 的 U+001C 至 U+001F 空白分隔也被保留。

`course_validation` 已实现v2只读结构与HTML5允许列表检查；`course_merge` 已实现records派生、Python字段摘要、版本/冲突与BODY/ANSWER原子合并、pending同版采用和目录缺席保留。旧固定完整记录/摘要及14组Python实际apply纯函数向量通过，不等于ZIP资产验证或数据库导入已完成。详情见 `migration/learning-business.md`。

仍未实现完整课程ZIP预览/冲突事务应用、正式数据恢复、目录聚合、任务生命周期、全文编辑和完整导出。`CoreError` 提供 `code/message/details`，课程版本冲突同样使用`version_conflict`语义。

## 旧实现核对记录

| 行为 | 当前有效实现 | 迁移注意事项 |
|---|---|---|
| 基础表 | `backend/storage.py:27` | 旧文件末尾 `init()` 有导入副作用；Rust 不保留该副作用。 |
| 列表搜索 | `backend/main.py:101` | 先 `casefold().split()`；`no./#` 前缀的纯 ASCII 数字按数据库 ID 搜索，其余词按 AND 子串查询。 |
| 题型推导 | `backend/question_types.py:13` 为旧基准 | 现用规则保留人工备注与明确题型；不再从标题推导。旧记录退出标题字段前，仅迁移保留既有题型。 |
| 课程哈希 | `backend/course_package.py:32` | SHA256 输入为排序键、非 ASCII 不转义、紧凑 `(',', ':')` 的 UTF-8 JSON。 |
| 字段基线 | `backend/package_import.py:28` | 每个 FIELDS 字段独立使用课程 JSON 规则；`question.get` 使缺失字段等同 JSON null。 |
| 课程与题目摘要 | `backend/package_import.py:52` | 原发布题目生成 source/incoming 摘要；整 manifest 在第 93 行生成课程 digest。预览基线在第 102/130 行包含已加载题目 ID，应用在第 169/172 行重新核对。 |
| 填写预览哈希 | `backend/content_exchange.py:22` | 排序键、非 ASCII 不转义，保留默认 `', '` / `': '` 空格。第 169 行连同 revision 在批次事务内核对。 |
| 原稿 | `backend/originals.py:23` | SHA256 对原始 PDF 字节；gzip level 9、mtime 0；读取按记录大小加 1 有界解压，再验证大小和 SHA256。 |
| ZIP 输入边界 | `backend/main.py:289`、`backend/course_package.py:314` | HTTP 入口 512 MiB；共享读取器仅按 ZIP 元数据限制解压总量 2 GiB，CLI 没有同一输入限制。新版必须统一流式实际计数。 |
| 备份与恢复 | `backend/main.py:360` | 旧备份正确使用 SQLite Backup API；恢复第 387 行仅依 ZIP 元数据限制 4 GiB，第 417 行直接复制数据库。新版需暂存校验、关闭连接、可恢复目录切换。 |

已识别的文档差异，尚未静默选取任何一方作为完整兼容结论：

1. `数据包协议.md:11` 要求格式版本为整数 2，但 `course_package.py:182` 仅按 Python 值比较，因此 2.0 也可通过；课程 JSON 第 319 行用普通 `json.loads`，未拒绝重复键与非有限常量。填写结果入口第 83 至 85 行采用更严格 JSON 读取。
2. `数据包协议.md:20` 要求动画拒绝导入；构建 `final_asset` 第 85 行检查帧数，导入使用的 `asset_kind` 第 64 行只执行容器校验，缺少同一帧数限制。
3. `数据包协议.md:113` 称 `panel_grid` 仅适用于 composite；`course_package.py:305` 实际还兼容 flowchart 的 1×1 整体标记。
4. `main.py:386` 恢复只核对备份 format，未核对 version，也未拒绝重复 ZIP 文件名。旧恢复允许缺少 datasets 表；新恢复须在保留历史兼容的同时明确新增校验。

最小后续协议验收可使用一个独立工作区、两个来源、四道题、一个重复引用的静态素材及一个原稿 PDF：覆盖重复导入、revision 升级/回退、本地正文冲突及过期预览、一个题篮快照及错题复习、填写预览单次应用和批次回滚、旧备份往返。恶意边界分别构造重复 ZIP 名、越界路径、错误哈希、动画素材、损坏原稿和实际解压超限，不需要全库导出。
