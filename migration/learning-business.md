# 学习记录业务迁移与本批验收

这批继续实现真实业务，不把可安装桌面壳当作迁移完成。测试只用临时工作区、固定合成向量和用户授权的E盘测试安装目录，不读取或修改正式题库及外部原资料。

## 已接业务

| 原界面行为 | 明确IPC | 本批范围 |
|---|---|---|
| 保存题目元数据 | `question_update` | 标题、类别、章、课时、知识点、方法、难度、备注；强制expected_revision，批次事务/查询投影同步 |
| 删除题目 | `question_delete` | 同事务删关联错题，保留旧题篮引用及冻结快照，跟旧有效入口一致 |
| 推荐 | `recommendations_list` | 从知识点关系索引选候选，原匹配分数、原因、难度分组、题干去重及排序 |
| 题篮列表/打开/保存/修改/删除 | `baskets_list/get/create/update/delete` | 顺序、分值、手动0/2行、公共设置、去重及快照摘要 |
| 创建/读取历史快照 | `snapshot_create/get` | 事务内冻结完整题目payload、稳定ID、revision、答案审核状态、items、settings；后改题目或删题篮不改快照 |
| 错题列表/详情/新增/修改/删除 | `mistakes_list/get/create/update/delete` | 题目关联、状态筛选、错因、笔记、重复新增复用原记录 |
| 复习记录 | `mistake_review` | 按时间追加，不覆盖历史；状态和笔记随事务保存 |

连同原四个只读命令共20个明确业务命令。每个新命令先校验可信主窗口及应用来源，数据库访问在后台线程，渲染窗口无业务权限。不新增本地HTTP服务或任意SQL/路径万能IPC。旧HTTP运行分支保留，仅作旧程序兼容；桌面不会回退Python。

全文题干、答案、审核、公式/LaTeX编辑仍明确拒绝，不过滤掉未实现字段后假报保存成功。React本来只提交发生变化的字段，因此本批元数据编辑可以走原编辑入口；不能称为完整题目编辑已迁移。课程导入、原资料目录、填写结果、完整备份恢复和三格式导出仍未接齐。

## 数据保持与兼容差异

- 所有写操作单独 `BEGIN IMMEDIATE`，正文记录和工作区修订号同事务；任何引用、数值或revision写失败均回滚。不在模块加载时创建数据库。
- 沿用旧记录JSON并保留未知字段，包括实际React保存时会重建三字段的`items`：按question_id及同ID出现次序继承旧项未知字段，不继承未提交的旧score/answer_space（仍取旧默认规则），不复活已移除项。这是修复无声丢失未知字段，非新增制作流程。
- 删除题目不会擅自改写旧题篮的孤立引用。读取题篮/冻结快照仍可用；若新保存或新快照引用已删除题，明确not_found。删除不存在的题篮/错题和重复新增错题保持旧no-op语义，不多增工作区修订号。
- 时间戳沿用现有Rust RFC3339 UTC格式（`Z`，可含纳秒）；旧Python通常是`+00:00`与微秒。语义均为UTC时间，新创建时间的文本格式差异显式保留；历史原字段不批量转换，课程兼容哈希函数不拿该格式代替旧固定向量。

## 课程导入继续推进的核心

新增 `course_validation` 与 `course_merge`，尚未暴露为可应用的课程导入：

- 原v2 manifest字段、身份/层级、来源覆盖、原稿课时引用、批准素材引用、复合图行列、打印提示及课堂参数只读结构校验。
- HTML5 tokenizer先检查所有原始标签/属性，再用HTML5解析器检查命名空间，防止解析器忽略的body/script等标签绕过允许列表。正文限制64MiB、20万token和128层起始标签预算；DOCTYPE、协议相对`//assets`、错误精确类型明确拒绝。这些安全/资源收紧必须与正常历史包差异验收一起看，不能当成旧全部接受集已证明。
- 搜索文本按原始HTML5文本token顺序拼接再按Python空白规则折叠，不取HTML5修复表格后的DOM顺序，以保留旧TreeParser的源文本顺序。正文、批准图片和原始manifest不改写。
- 原records派生、13字段Python紧凑JSON哈希、课程版本、分类、BODY四字段与ANSWER两字段整体合并、默认keep、本地pending同版本采用、旧题型基线、目录移动及缺席题保留已实现纯函数。
- 课程/素材版本保持任意长度正十进制整数，不新增i64/u64上限。固定旧完整记录、字段/题目/课程摘要和14组旧Python实际apply全payload向量比较通过。向量生成器只读取旧源码AST并使用内存SQLite，不import旧storage，不读正式数据。

仍须完成ZIP暂存资源原生校验、预览缓存和过期基线、备份前一致性快照、数据库apply事务、素材/原稿不可变发布与崩溃恢复协调，再接原生文件选择和目录预览。不能把上述纯函数校验或14向量当成课程导入已经完成；正式导入保持关闭。

## 最小充分测试

- 核心67项通过：27库内（本批课程结构/合并/学习/推荐/删除等），既有40项共享SQLite/投影、JSON/ZIP/原稿/备份校验回归；无失败、无忽略。学习记录专测包含8类修改在SQL已执行但revision写失败时完整回滚、未知字段、旧孤立历史、快照冻结。
- 桌面9项通过，包含身份隔离、路径/Junction与现有权限边界。前端离线生产构建通过；9组服务路由和6组取消检查通过，结构化code/details与旧HTTP路径/body/signal保留。
- `--prototype-business <新绝对目录>` 只在指定新合成工作区创建两题，通过真实主窗口IPC执行题篮/快照/元数据编辑/并发冲突/推荐/错题复习/删除闭环，并验证渲染窗口写命令被ACL拒绝、无HTTP回退。该测试不是普通启动自动造题入口；普通E盘工作区仍为空。
- 未改打印规则、React布局和CSS，故不重复全库导出或既有WPS/Word/PDF验收。原生业务IPC成功不等同于所有按钮人工视觉验收，字体、完整导出、任务生命周期和干净断网安装门槛仍保留。

源码 `Cargo.lock` 因core显式引用已存在的固定 `kuchikiki=0.8.8-speedreader`、`html5ever=0.29.1` 更新到SHA256 `a1ef3a22593405b03779c447ec4bd7a11e1c466edc49b3e0f0713dbed00a0421`；没有浮动升级注册表版本。前端锁文件保持不变。之后构建均使用`--locked --offline`；NSIS工具仍有既有HEAD边界，见安装说明。

具体日志及Debug/Release/安装结果在 `qa/rust-migration/learning-business/`。本批仍不是全部重写交付完成，不以原型安装测试替代业务/离线发行验收。

## 已更新的实际测试安装

`E:\实验\4\feichang-math-test-install.exe` 已由新NSIS测试包安装，不是仅把新EXE手工复制进去。版本号仍为内部原型0.1.0，构建指纹为 `891ad2d9ba63b0e5dd86db0951281d6aa294705efde3093f3ba241f10912647a`，安装payload SHA256 `fd1f652e5e4dcd0ff40b6fa8250f7e493361c22a5e123479982b74908d10701f`。

- 安装包：233380458字节（222.569 MiB），SHA256 `4d99b86e94f2d26ae762a6d7a9285540698ff7108acff11297fa36113be492d3`；程序文件32798199字节（31.279 MiB），不含用户数据/共享Runtime。与v5数据不可混用，不是完整功能版的最终体积结论。
- `installed-run-v6/installation-result.json`：实际32项资源校验、空库启动、单实例、卸载保留DB/WAL/SHM与同包重装通过；替换前后E盘普通测试库仍为0题。v5到v6为同版本原型卸载/重装替换，不是正式跨版本升级验收。
- `installed-business-ipc/installed-business-verification.json`：以安装目录为工作目录，从真正安装的EXE另建QA工作区，20个不同业务命令均已真实执行，涵盖写入/读取/删除、版本冲突及写ACL，无HTTP回退。没有给E盘普通题库自动添加合成题。
- `installed-business-ipc/sqlite-readback.json`：随后以只读SQLite独立回读，题目/篮/错题各为0、冻结快照仍1条，两题完整历史、revision、未知字段、答案审核和手动0行保持。该独立检查仅作为开发验收，不是应用运行依赖Python。
- `lock-identity-verified.json`：与既有依赖清单比较，589项包身份与checksum相同（586项registry、3项workspace）；只有core直接依赖边及目标特性变化。首轮对比曾把清单的`workspace path`标记与Cargo空source误判为3项差异，保留原报告并在规范化标记后逐项验证，不豁免真实registry变化。

可重复安装业务验证：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File E:\实验\文1\migration\test-business.ps1 -BuildResult E:\实验\文1\qa\rust-migration\learning-business\installer-build-v6\build-result.json -InstallationResult E:\实验\文1\qa\rust-migration\learning-business\installed-run-v6\installation-result.json -OutputDirectory E:\实验\文1\qa\rust-migration\learning-business\新的业务验证目录
```

仍复用本机Runtime150.0.4078.65，未执行内嵌微软Runtime安装器。干净断网环境、主窗口人工视觉/真实触控、未保存退出保护及完整业务/导出没有因此通过。早期Debug验证指纹不同，只以本节安装版指纹和同指纹结果作为当前安装证据。
