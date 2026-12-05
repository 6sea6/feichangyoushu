# 实书教材树与工作区归位

种子为 `curriculum.pep-supplied-6vol.seed.json`，收录提供的六册实书已核目录、几何正文子节：6 册、34 章、12 个册级综合与实践。每个节点保存稳定 ID、父 ID、kind、标题、正式编号（没有编号则 null）、印刷/PDF 页、PDF SHA-256、核验状态、版权状态与种子版本。物理页为 1 起始。版权状态不完整意味着不能据文件名认证最终印次；尤其九下“27年春”不构成版次证明。未核的更细代数标题不补造；增加节点时提高 seed_revision 并考虑投影重建。

教材层级允许 edition → volume → chapter → section → subsection，以及 volume → integrated_practice；章/节可有 reading、history、exploration、technology、activity、summary 等非编号栏目。八上最短路径问题在独立 practice94，不能挂到第 15 章数学活动；18.1.2.1/18.1.2.2 属于教辅来源目录，默认映射到教材 18.1.2。

Rust `curriculum` 模块维护两张独立业务表。`curriculum_tree` 查询树；`curriculum_question` 返回有效归属、来源、正文 revision、归位 revision、课时 revision 和可辨认分问。`curriculum_place` 接受最多 200 个 `{id,source_key,expected_revision,expected_binding_revision}`、scope、node_ids、reset；`curriculum_bind_lesson` 检查课时身份与版本并改变整课默认归属。node_ids 最多 12 个，不能绑定册或版本层。reset 删除该作用域的覆盖并恢复继承，空 node_ids 则明确清空该作用域。

同一题默认整题归属仍供未覆盖分问使用；分问明确归属优先解释该分问，筛选取所有有效归属的并集，不能把分问匹配包装成整题等价。课时整体调整保留单题例外。归位版本是独立冲突令牌，不更改答案、审阅状态、题目正文 revision、旧标签、题篮和冻结快照。未有明确节归属的章节范围标为待归位；不是把“没有章”当作唯一待归位条件。

主入口为“教材内容与归位”，旧词表折叠到兼容区。题库按教材树子树筛选；归位队列可按教材范围浏览并批量归位。编辑页可单题/分问归位。三处推荐统一执行几何门控，另有惰性加载的“主动浏览同教材内容（不保证同类）”。

v3 课程包和 AI 填写 schema 保持原格式。本阶段只预留独立教材业务层与派生几何 Profile 接缝；AI 解题草稿、检索 sidecar、正式答案采纳与教师版带备注显示均未接入，不得把 Profile 当作审核后的正式解答。

兼容方向：新程序读取旧工作区与旧备份并补建教材基座；含教材业务表的新备份须由支持这些表的新程序恢复，未宣称旧版二进制可读新业务表。历史题目、标签和课程 v3 包保持原格式。
