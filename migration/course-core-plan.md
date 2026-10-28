# 课程 v2 核心迁移准备

日期：2026-10-24。范围：只读核对现有源码、文档、测试与阶段 0 固定向量，准备阶段 2 的实现和验收；**本文件不是课程导入已完成或测试已通过的报告**。本次没有导入旧 Python 模块，没有启动旧服务，没有读取正式 `data`，没有重新制作批准素材或课程包。

## 1. 对照来源与有效入口

| 依据 | 当前职责 |
|---|---|
| `AGENTS.md`、`README.md`、`数据包协议.md`、`打印图片规则.md` | 保护正式数据、保留协议和公共排版、最小充分验收 |
| `backend/course_package.py:181` | 发布清单、素材与原稿内容校验；制作和读取共用 |
| `backend/course_package.py:109` | 制作清单、当前审批记录和原资料转发布包；不能在导入时重新执行 |
| `backend/package_import.py:32`、`:83`、`:156` | 发布题目派生、只读预览、确认合并 |
| `backend/catalog_structure.py:14`、`:95`、`:103` | 可选逻辑目录和来源、显示树身份 |
| `backend/question_content.py:6`、`:20` | 唯一正文派生与题图关联校验 |
| `backend/import_structure.py:5` | 只读导入前后目录投影 |
| `backend/question_types.py:10` | 本地手工题型覆盖与历史分类回退 |
| `backend/originals.py:11` | 原 PDF 旧版可读性检查与原字节存储 |

有效旧入口是 `POST /api/packages/preview`、`POST /api/packages/apply`、`GET /api/catalog`、`GET /api/originals/{course_id}/{original_id}`；制作命令为 `python -m backend.course_package build/validate/import/preview`。直接 HTML 路径导入已关闭，现有测试要求该 HTTP 入口返回 405；不能借本次迁移重新开放。旧 `source_updates` 和 `legacy_catalog.json` 仍有历史记录兼容用途，不等于授权新的 HTML 导入。

桌面目标使用独立 `package_preview` / `package_apply` 等命令，参数是原生选择取得并验证的文件句柄或受管标识，不接收任意 HTTP 路径或 SQL。预览不写题库；确认必须使用重新检查的预览基线。CLI 与桌面共用核心，不另做一套导入规则。

## 2. 发布 ZIP 和 manifest 的实际规则

### 2.1 容器、身份与目录

- ZIP 只有一个 `manifest.json`，其余文件名只能为 `assets/[0-9a-f]{64}.(png|webp|svg)` 或 `originals/[0-9a-f]{64}.pdf`。大小写、后缀和目录固定；拒绝重复文件名、未声明文件和未引用素材。**显式目录条目 `assets/`、`originals/` 也不是旧有效入口允许的文件。** 不含原 HTML、脚本、制作路径、个人记录、审批页或候选文件。
- 普通发布身份由 `identifier()` 校验：非空字符串 `[A-Za-z0-9_.-]+`，适用于课程、章、课时、栏目、题目、页、题图实例、素材与原稿 ID。它不是逻辑目录 ID 的规则，不能混用。
- 顶层恰好为 `format/version/course/chapters/questions/assets/originals`；`format=math-bank-course`，目标协议只接受整数 `version=2`。课程 `revision` 与格式版本分离。
- `chapters[]` 恰好为 `id/title/lessons`；`lessons[]` 恰好为 `id/title/sections`；`sections[]` 恰好为 `id/title/question_ids`。章 ID 在全包章中唯一、课时 ID 在全包课时中唯一、栏目 ID 在全包栏目中唯一；三个不同层级的 ID 不共用唯一性集合。
- `questions` 非空，每题恰好被一个栏目的 `question_ids` 引用。栏目引用序列、章/课时/栏目数组顺序共同决定来源顺序；不能改为题号排序或哈希映射迭代顺序。题目、正文页、题图实例 ID 分别在全包范围唯一；同一素材允许多个独立图形实例引用。
- HTTP 上传读取上限为 512 MiB；旧共享 `read_package()` 另按 ZIP 元数据限制展开总量 2 GiB。新核心保留这些边界并流式检查**实际**累计展开字节，不能只信元数据。旧 CLI 没有 HTTP 层的 512 MiB 检查，是新旧差异；新统一入口应明确采用 512 MiB，不把旧缺口当功能。

### 2.2 course、逻辑路径与来源

`course` 必需 `id/title/revision`，仅可另带 `catalog/classroom`。`revision` 为非 bool 的正整数；课程标题非空。

`catalog` 必需 `source/paths`，可选 `section_sources`，不允许其他键：

- `source` 恰好 `{id,title}`；两者为去空白后非空字符串，ID 为 `[A-Za-z0-9_.:-]{1,160}`，**允许冒号**。`section_sources` 是本包已有栏目 ID 的子集映射，每值使用同样的来源结构；未覆盖栏目回退 `source`。相同来源 ID 的标题必须完全相同。
- `paths` 键必须恰好覆盖本包全部栏目。每条路径 4–10 层，节点恰好 `{id,title,kind}`；节点 ID 使用上述允许冒号的 160 字符规则，标题非空；前三层必须依次为 `course/chapter/lesson`，末层为 `section`，第三层之后只允许 `topic/section`。
- 同一路径不能重复 `(kind,id)`；同一个完整父路径前缀下的节点标题必须一致。身份按 `(kind,id)` 和父路径确定，不按相同标题猜测合并。
- 未给 `catalog` 时，逻辑路径是原 `course→chapter→lesson→section`，来源为课程 `{id,title}`。给了它也不改变原 `source_chapter/source_lesson/source_section` 或原稿关联；这些仍使用发布目录身份。
- 显示树在课时下插入虚拟 `source`，身份包含完整父路径和来源，隔离同名栏目。内部始终保留该层，React/课堂 HTML 在只有一个非空来源时隐藏整层和空白；这不是写回发布 `paths` 的新层级。

`classroom` 一旦提供必须恰好含六个有限数字，拒绝 bool：

| 字段 | 默认 | 接受范围（1600×900 画布像素） |
|---|---:|---:|
| `figure_height` | 360 | 140–600 |
| `figure_center_x` | 1040 | 100–1500 |
| `figure_top` | 350 | 90–700 |
| `figure_right` | 1514 | 300–1514 |
| `figure_max_width` | 1200 | 100–1428 |
| `figure_text_gap` | 18 | 0–80 |

历史公共高度 400 在课堂导出副本归一为 360 属于渲染兼容，不应在导入时批改正式 JSON 或摘要；其他明确人工参数仍保留。

### 2.3 题目、页与图形

题目仅允许 `id/title/number/pages/knowledge/methods/difficulty/answer_html/answer_reviewed/print_layout/question_type`。`number` 原样保存，不依据数据库 ID、章内序号或正文数字重建；未提供默认空字符串。`knowledge/methods` 默认 `[]` 且必须为文字数组；`difficulty` 默认 3，限非 bool 的整数 1–5；`answer_html` 默认空，`answer_reviewed` 默认 false 且必须为 bool。明确 `question_type` 仅允许“选择题/填空题/解答题/综合题/待判断”；缺失时仅从**精确相同**的栏目名派生，否则“待判断”，栏目名本身不改。

`pages[]` 非空，页仅允许 `id/html/layout/compact/compact_reason/figures`。`layout` 默认 `text`，可为 `text/right/bottom/options`；紧凑页必须有非空原因。`right/bottom` 最多一图，`options` 最多四图，`text` 没有旧版的图数上限。不允许用整题截图代替可编辑正文。

图形实例仅允许 `id/asset_id/src/alt/label/placement/layout_revision`；`id/asset_id/src` 必需，`alt/label` 缺省空字符串，`layout_revision` 是可选历史布局标记。`src` 去掉前导 `/` 后必须精确匹配该 `asset_id` 的已批准素材文件和 ZIP 实际文件；存储继续用 `/assets/<hash>.<ext>` 逻辑引用，显示时再转换资源 URL，不在正文中批量改写为本地绝对路径。`placement` 如给出恰好为 `x/y/width`，要求有限数值，范围分别 `0–1500 / 90–760 / 100–1450`。

正文允许列表以 `course_package.py` 的 `BODY_TAGS/BODY_ATTRS` 为基准：普通段落、列表、表格、上下标及现有 MathML 元素；不包含 `img/a/script/iframe`，题图走独立结构。HTML 属性禁止事件、任意 URL 和外链；`xmlns` 的 `http://www.w3.org/1998/Math/MathML` 不能误判为 Windows 绝对路径。`style` 若含 `url/expression/@/尖括号/反斜线` 被拒绝，旧制作清理器对其他 style 省略输出。完整允许列表应移植为一个公共层，覆盖导入、编辑、恢复，而不是为三入口复制。

### 2.4 print_layout 与原稿/素材

`print_layout` 可完全省略，也允许 `{}`。如提供必须为对象，仅允许 `html/layout/figures/figure_flow`：

- `html` 是旧包的显式连续打印正文；验证安全 HTML 后保留兼容，新制作不再复制第二份正文。缺失时从 pages 派生打印副本。
- `layout` 默认 `auto`，可为 `auto/text/right/bottom/options`；`figure_flow` 默认 `auto`，可为 `auto/row/question-right/options-right`；后两个要求存在题图。
- `figures` 可省略（使用本题所有课堂实例），显式数组仅允许引用本题实例。每项必需 `id`，可带 `width_mm/role/repeat/complexity/panel_grid`；宽度为有限非 bool 正数；`role=diagram/grid/flowchart/composite/option`，默认 diagram；`repeat` 为 bool，默认 false，重复引用必须在该次引用明确 true。
- `complexity=simple/standard/complex`，旧图缺标继续兼容；新制作 `--require-figure-complexity` 才要求本题所有图均有标注，不能对读入历史包强制补标。
- `panel_grid` 恰好 `{rows,columns}`，两值为非 bool 的整数 1–16；当前实现接受 `composite` 或 `flowchart`，但 `flowchart` **只能 1×1**。`--require-panel-grid` 仅在新制作时要求 composite 明确填写。尺寸使用当前公共打印规则，不在导入器按题号计算布局。

`assets[]` 每项恰好 `id/file/approved_revision`，素材 ID 唯一；审批版本为非 bool 正整数。文件名 SHA256 必须匹配**发布原字节**，扩展名与实际容器一致；允许多个不同素材 ID 指向同一哈希文件，但每个 receipt 对应的文件都必须在本题图形中被引用。PNG/WEBP 不在导入时重新编码、改 ICC、缩放或去底纹。安全 SVG 不得有 script/foreignObject/iframe/object/embed、事件属性、DOCTYPE/ENTITY 或非 `#` 的资源引用；精确旧 regex 与新 XML/SVG 解析器接受集必须用样本对照，不能假设同名库等价。

`originals[]` 可空；每项恰好 `id/title/file/lesson_ids`，原稿 ID 唯一，标题非空文字，文件按原 PDF 字节 SHA256 命名。课时数组非空、无重复，且全部属于本包有效原始课时。不同原稿记录可以引用同一文件。校验 `%PDF-`、原字节 SHA256、可读且至少一页、无需密码；新原生 PDFium 与旧 PyMuPDF 对边缘 PDF 的接受差异仍需对照。入库后保存原字节大小和 `originals/<hash>.pdf.gz`，gzip9、mtime=0；下载解压校验后必须恢复原字节，不经过重排导出。

制作 `build` 才读私有审批记录：`userApproval=approved` 且 `approvedRevision`（回退 mergedRevision）等于当前 `candidateRevision`（默认 1），清单所选图与当前批准候选原字节相同。静态 JPEG/GIF 转无损 PNG/WEBP 后核对尺寸、RGBA、ICC；动画拒绝。审批记录和制作路径不能进入发布清单。**导入不是重新制作或重新审批。**

## 3. Python 哈希与正文派生顺序

全部课程摘要使用 `course_package.canonical(value)`：`json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')`，然后 SHA256。键按 Unicode 码点排序；数组不排序、不归一 Unicode；保留 Python 整数/浮点、负零和指数规则。不可用 Rust 默认序列化替代，不能把填写模板的带空格 digest 混进来。

| 使用位置 | 输入对象 |
|---|---|
| `datasets.digest` | 完整已校验发布 manifest，**不是 ZIP 文件字节** |
| `source_sha256/package_incoming_hash` | 完整发布题目对象 source，**不是派生后的入库题目** |
| `package_baseline[field]` | 下面 FIELDS 的单独 `question.get(field)`；缺失与 null 同为 null，空数组等不同 |
| 预览 `baselines[id]` | 已有完整题目 payload **加数据库整数 id**，包括未知字段、revision、笔记 |
| 预览 `dataset_baseline` | 已有完整 dataset，首次课程为 null |

FIELDS 顺序及名称必须保留：`title, number, question_type, stem_html, pages, course_layout, print_layout, answer_html, answer_reviewed, knowledge, methods, difficulty, classroom_layout`。BODY 原子组是 `stem_html/pages/course_layout/print_layout`；ANSWER 原子组是 `answer_html/answer_reviewed`。`classroom_layout` 是课程公共参数，属于 FIELDS 但不是 BODY；课堂**正文页** `course_layout` 在 BODY 中，二者不能混淆。

入库派生保留以下区别：

1. 按发布目录次序寻找题目，建立 `source_key=course:<course.id>:<source.id>` 与独立 `source_question_id`。数据库整数 ID 是个人记录关联身份，首次插入才分配。
2. 原 pages 深拷贝到 `course_layout`；`compatibility_pages()` 生成每页 `div.qtext`，按课堂图序加入 `img`、选项类和可选图注，再外包 `div.source-page` 得 `stem_html`。转义规则、空图注省略和属性拼写会影响字段基线，必须先有固定字节向量再替换序列化器。
3. `source_pages` 冻结初始兼容页；`question_content.content_from_pages` 最终重新计算 pages/stem/print_layout/plain_text，搜索文本是 HTML 文本合并空白，不是先前简单去标签的中间结果。`source_pages`、`source_sha256`、`source_file` 不在 FIELDS 内，但更新分支会刷新。
4. 带入 `catalog_path/catalog_source`、原目录身份和 `classroom_layout`；显示 `group/chapter/lesson` 取逻辑路径标题，`source_lesson` 仍为原稿关联用原课时 ID。
5. 初始化空 notes、reviewed=false、body_edited=false、transcription_status=original_text、revision=1、created_at；带入题目元数据和答案审核。最后记录上游题目摘要和派生字段基线。

校验 HTML 与生成安全显示副本不能悄悄改变用来判同版本内容的原 manifest/source。旧 `validate_document` 调用 `body_html()` 主要作拒绝校验，未把其返回值写回；制作 `build` 才使用返回的清理结果。重序列化 HTML、删 benign style 或补默认字段后再求包摘要会改变既有摘要，是必须单独解决的兼容风险。

阶段 0 固定向量位于 `qa/rust-migration/baseline/run-20261023`；Rust 固定测试应复制必要向量到自己的 fixtures，运行不依赖历史 QA 目录。现有代表值：

| 向量 | SHA256 |
|---|---|
| synthetic-course.zip 原字节 | `54c007725ab649b6f5c0b1c13fd7168b2b2f9dcecb5e5daa11f30120f902fbad` |
| manifest digest | `70addf60a3ecf660e1559d0a3c89094ebbda665d49ea941ab3a1149673cdb930` |
| 发布题目 incoming hash | `d0bec7cb9f2e5515b6dde9c09fa8cbdf0034e4a83ddc744d004ed99cc6d34103` |
| 不存在 dataset（null） | `74234e98afe7498fb5daf1f36ac2d78acc339464f950703b8c019892f982b90b` |
| 已有完整 dataset baseline | `783507d2bdbb6579ea4c073f10fe421139a24ff269c682e610f558378867407a` |
| 已有完整 question+id baseline | `49f8266bc43a7bebf23b2502225bae1a16d91322cbad6255eb71228417e87e13` |

该小包只有自制 SVG、1题，无原 PDF 或真实批准图。重复预览实录为 new=0/updated=0/unchanged=1/conflicts=0，不足以证明升级、冲突或图片原稿全兼容。

## 4. 预览与冲突分类

旧预览先完整校验 ZIP 与 manifest 并派生 incoming，再读取已有 dataset 和题目。`revision` 较旧拒绝；同 revision 而完整 manifest digest 不同也拒绝；同 revision 同 digest **仍进入逐题冲突逻辑**，不能直接跳过，因为此前保留本地的 `package_pending` 允许再预览后明确采用同一新版。

已有记录先查完整新 `source_key`，再查 `legacy_catalog.json.aliases` 的显式历史映射。别名命中必须复用整数 ID，保留旧 source_key，以 `package_source_key` 连接新包身份；不按题号、正文相似度或同名猜测归并。

分类按旧分支顺序执行：

1. 找不到记录为 new。
2. 无 `package_baseline` 且 FIELDS 有差异为 conflict，保守保留历史人工内容。
3. 当前值与 `package_pending.fields` 对应 incoming 仍不同为 conflict。
4. 相同 `package_incoming_hash`：逻辑路径/来源/公共课堂参数变化，或缺失旧题型基线且无明确题型可补为 updated；否则 unchanged。本地与同一已收上游不同本身不反复认定新冲突。
5. 不同 incoming hash：同字段本地/上游都偏离旧基线且互不相同，或 ANSWER 两边均变化，或 BODY 上游变化同时本地 BODY 变化/body_edited/reviewed，均为 conflict；其余 updated。

预览返回 `preview_id/package/counts/changes/originals/structure`。changes 含稳定 key、现有整数 id 或 null、kind、不同字段、local/incoming 及完整路径标题。旧 `_preview_question` 只为当前题实际引用的图生成 data URI，深拷贝后显示；不能污染缓存里用于 apply 的原记录。Rust 应改为受管临时资源协议，避免全包 base64 经 IPC 传输。

`structure` 由 before 和只读 after 投影生成：新题使用临时 incoming 身份，已有题即使正文保留本地也投影新版目录元数据；未提及题不删除；同课时未变化来源的题数保留对照。节点状态 new/updated/renamed/unchanged/empty，计数 new/reused/renamed/empty；moves 以原/新路径标题分组，来源变更另体现在来源计数和节点身份中。只展示本包涉及分支，但父目录计入原有全部题数。

旧缓存 token 存内存、30分钟单调时钟到期，进程重启失效；缓存含完整 dataset 和所有已命中题目的全对象基线。Rust 要按任务容量限制缓存并持有只读暂存输入，不把限制弱化为仅比较 revision；未知字段或笔记变化也应使旧预览失效。

## 5. 确认应用的事务与合并基准

1. token 存在且未过期；`use_incoming` 必须是本预览 **conflict key 的子集**，不接受整数题号或非冲突题。默认空，保留本地。
2. 进入工作区写串行区与 `BEGIN IMMEDIATE`。重读 dataset 全对象摘要和每个已命中题目的完整 payload+id 摘要；不同/缺失报版本冲突并整批回滚。首次预览到应用之间另一导入创建 dataset 也因 null 基线不同而拒绝。
3. 在任何业务写入前通过 SQLite Backup API 建立恢复前备份。旧回调读取已提交快照，不复制活动数据库文件。
4. 素材按哈希只新增，已有文件须校验内容且不覆盖批准原文件；原稿同样不可变。旧 DB 事务不会撤销已写的新文件，Rust 应先准备不可变内容并以事务/恢复记录协调发布，失败清理未引用暂存，绝不能覆写同名旧文件。
5. 新题插入一次；已有题深拷贝旧 payload（保留未知字段与个人 notes）。**无论 unchanged 或保留冲突，目录路径/来源/原目录身份和 package_source_key 都采用新版映射**，稳定整数 ID 不变。
6. 非 unchanged 才执行字段合并、revision+1、updated_at。未选采用新版的冲突仍可合并与本地不重叠的上游字段，不是整题全字段拒收。
7. BODY 四字段始终整体替换，并同步 plain_text；只有上游 BODY 改变（或明确采用 pending BODY）且未 keep、且本地 BODY 未变化或已明确选择时才替换。替换后 reviewed/answer_reviewed/body_edited=false；不能把新打印层/课堂页拼到本地题干上。
8. 其余 FIELDS（排除 BODY、ANSWER）按“上游改而本地未改”合并，明确采用时也可应用上游/pending字段。旧题没有 question_type 基线且有明确本地题型时，未明确选择不能覆盖。个人 notes 的最后一个手写 `【题型：…】` 仍是显示覆盖，历史 `【网页模型分类】` 不压过明确字段。
9. ANSWER 两字段成组替换，不把旧答案审核状态套给新答案；BODY 替换后最终强制 answer_reviewed=false，即使发布包标为 true。
10. keep 冲突时，写 `package_pending={incoming_hash,fields,incoming}` 保存仍不同的 FIELDS，并**推进 package_baseline/package_incoming_hash 到本次上游**；明确采用或其他非 keep 更新删除 pending。source_pages/source_sha256/source_file 在非 unchanged 分支刷新，即使 BODY 因冲突保留。
11. 原稿记录按原稿 id 合并，新记录替换同 id，未提及旧记录保留；dataset 采用新 course 元数据、合并后的原目录、新摘要。目录合并先用新顺序，旧未出现题追加到其原章/课时/栏目，必要时补回旧祖先；移动的同一稳定题不能重复追加。
12. 提交后才消费 token，返回 new/updated/kept_local/question_ids/previous_backup。不修改 baskets、mistakes、snapshots、settings；历史快照冻结内容不能重指向现题。投影与正文在同一事务更新，目录缓存以工作区修订号失效。

## 6. 需显式保留的差异记录

| 文档或实现差异 | 本次核实与迁移处理 |
|---|---|
| 协议笼统称“身份只含字母数字点下划线连字符” | 普通发布 ID 如此；有效 catalog source/node 实现另允许冒号、限160字符，不能收窄 |
| 协议复合图旧段落称“仅composite”“本次只用于屏幕，Word/PDF不变” | 当前 validator 允许 flowchart 1×1；README、打印规则及 v2 build/import/edit/backup 测试已采用有标记复合图打印尺寸。迁移按现有效行为，不沿用过时句子删掉打印支持 |
| 文档 version 为整数2，旧判断是 Python `document['version'] != 2` | 静态可见 2.0 会相等；新严格整数规则是明确协议校验收紧，不把偶然宽松当承诺；需单独拒绝向量 |
| 文档声称静态图片，`final_asset()` 检查 n_frames，导入 `asset_kind()` 只 verify | 旧制作拒动画，但导入路径并未显式检查帧数；新统一图像校验必须拒绝动画，不能静默压平。当前是静态源码发现，尚未以动画包实测 |
| 部分字段只有白名单/真值检查，无统一精确类型验证 | 如章节标题类型、compact、图 placement 的 x 对 bool 的 `isinstance` 宽松。新类型校验必须给错误并登记边界，不模仿潜在异常或把错误输入当历史有效数据；有效发布样本仍要不变 |
| 旧 JSON 允许重复键后者覆盖、ZIP只看元数据限额 | 新严格 JSON 与流式 ZIP 安全层有意拒绝，不应保留可歧义/绕限制行为；不意味着课程语义校验已完成 |
| 旧 `asset_kind` 用 SVG regex 而不是完整解析 | 新 usvg/resvg 可能拒绝旧 regex 接受的破损 SVG；有限真实安全样本和通用边界对照后再决定，不无声扩/缩接受集 |
| 旧预览加载全部题目，内存保存整包二进制 | 新核心要避免不必要全库 payload 和全包 IPC；但冲突对象完整基线、目录受影响分支计数、个人未知字段仍需等价，不能为性能删语义 |
| 旧文件新增与 DB 提交不是单一原子事务 | 修复写失败清理/崩溃恢复，不声称旧行为本身提供可恢复原子发布 |

以上差异不授权批量修改既有正文、审批素材、原 PDF 或重新制作全库。类型/安全收紧与正常数据兼容必须分别报告。

## 7. 最小充分覆盖与实施门槛

按公共能力分层，不默认全库导入或重复所有导出。旧测试在本次仅阅读，**没有重新运行**；名称代表已有测试意图，不代表 Rust 已通过。

| 最小样本组 | 一次组合覆盖 | 对照旧测试 |
|---|---|---|
| 固定摘要与派生 | 阶段0单题包；原题/派生题字段基线；中文、数学字符、浮点尺寸、null/缺失、嵌套、负零；输入SHA不变 | `python-json-hashes.json`、`protocol-fixtures.json`；`PackageTests.test_math_symbols_survive_and_executable_markup_rejected` |
| 小型目录与版本 | 2来源、同名栏目、连续原号11/12、可选逻辑路径；空库导入、相同包、升版新增/缺席、旧版/同版异内容拒绝；单来源隐藏投影 | `test_preview_stable_ids_versions_and_no_deletion`、`test_logical_catalog_merges_existing_identity_and_preserves_package_ids`、`test_catalog_sources` |
| 冲突状态机 | BODY原子冲突默认keep→pending→同版本明确采用；标题独立更新；ANSWER审核原子；无基线别名/旧题型；笔记/题篮/错题/快照冻结 | `test_title_only_incoming_preserves_local_body_and_learning_records`、`test_conflict_default_pending_and_same_version_can_adopt`、`test_answer_and_review_merge_atomically`、`test_explicit_legacy_alias_reuses_integer_id_and_keeps_unknown_baseline`、`PackageV2Tests.test_print_body_is_atomic_with_local_stem` |
| 预览与事务失败 | 预览无DB/素材写；预览后改 notes/未知字段、另一次导入、更改/删除题目、token过期；非法选择；一次素材/原稿失败注入，DB及投影不部分提交、旧文件不改 | `test_stale_preview_and_invalid_inputs`；新增工作区事务与发布失败用例 |
| 目录投影 | 重命名与同名不同ID、移动、保留缺席题、保留冲突仍换归属、来源转移、父目录全计数；apply后目录与preview一致 | `test_import_structure` 六例，不再重复全套课程导出 |
| 内容/文件矩阵 | 一份安全MathML+PNG/WEBP/SVG+重复原稿+复合图包；哈希/容器/动画/脚本/非法引用/页图ID重复/未用文件/绝对路径/非法panel/无效PDF拒绝 | `PackageV2Tests.test_strict_v2_originals_and_print_references`、`test_mathml_namespace_is_not_a_windows_path`、`test_composite_panel_grid_rejects_invalid_counts_and_roles`、`test_originals_deduplicate_and_restore_exact_bytes` |
| 三入口接线 | 同一个已校验合成包的制作预览、目录、题篮各选一代表；metadata与可编辑正文/原图/原稿不变；CLI validate/preview不创建DB | `test_maker_preview_cli_does_not_initialize_a_question_bank`；实际PDF/WPS/离线HTML另由导出验收执行 |

建议实现顺序：

后续实装进展：`course_validation` 和 `course_merge` 已落地只读结构及纯合并，旧完整记录/摘要和14组旧Python实际apply向量通过；尚未完成ZIP资源原生校验、预览缓存、数据库apply和素材发布。见 `learning-business.md`，不能将局部纯函数通过记作本计划全部完成。

1. 固定 v2 manifest 结构校验 + 独立内容允许列表 + 数据/图片/PDF跨层校验结果，保留原 Value 给摘要和未知持久化记录。
2. 先完成只读 records 派生和全部阶段0字节/摘要比较，再做纯函数 preview/conflict/目录投影；避免一边接UI一边猜旧哈希。
3. 接显式工作区事务 apply、不可变素材/原稿受管发布、目录合并与投影；用一个小型工作区完成状态机及失败回滚。
4. 最后接任务、原生文件选择、受管预览资源和桌面/CLI；保留旧入口作为开发差异对照，不调用旧服务兜底。

进入正式课程导入前必须同时满足：哈希字节一致；内容与资产安全校验完整；版本/冲突/过期预览/事务失败通过；旧记录与个人关联保持；真实原稿恢复字节和PDF可读；正式数据未修改。当前通用 JSON、ZIP、原稿、SQL 投影和原型导出只提供基础能力，**尚未实现本计划的完整 v2 语义校验、预览/apply、目录、课程CLI或上述组合验收**。阶段1字体/完整数学兼容等门槛也仍独立有效，不能由本文件取消。
