# V2/V3 候选推荐边精判（Edge Judging）作业规范

本规范用于对 `feichang-math.exe retrieval candidates`（V2 Top-12 有向对或 V3 `--cluster-aware --exclude-judged --per-part` 对称原型对）进行逐对数学精判，产出符合 `D:\Lab\1\content\retrieval.edges.schema.json`（`version: 1 | 2`）的推荐边 JSON。

## 1. 核心原则
1. **先读真实题干、完整分问解析与 PNG 实图，禁止盲从归属摘要**：
   - V3 卡片已按**分问保底预算**展示完整多问解析，并将**题干与解析置于“已有分问归属”之前**，避免后问被截断或盲从摘要回声。
   - 必须核对双方完整题干、完整分问解析及全部批准原题图（通过 Drive 链接直读的高清原图 PNG 或 2×2 标注拼图）。凡 `reason_zh`/`diff_zh` 涉及图形性质（轴对称、中心对称、平行、垂直、作图痕迹等），必须以实际 PNG 题图和题干为准；若卡片已有 `solution_summary` 含未核实或与图不符的表述，严禁沿用。
2. **绝不凭同章节/同词条/同宽桶直接给高分**：必须核实核心构造、主方法与目标一致；同时遵守**全六册跨学段防火墙**（`7a < 7b < 8a < 8b < 9a < 9b`：低年级指向更高年级新定理/新章节默认最高 `related`；高年级指向低年级仅可作为 `directed: true` 有向边或 `related`，严禁作为无向边反向泄漏！）。
3. **概念与题型防火墙（精确按绑定分问判定，禁止多问绕过）**：
   - `definition` / `recall_properties`（纯概念定义与性质回忆）与实作计算/求解/证明/作图之间，**任一方向最高 `related`**，严禁 `equivalent` 或 `variant`。
   - `recognize` / `judge_true_false`（辨析与真假判断）与实作计算/证明/作图/建模之间，**严禁 `equivalent`**，且与 `prove`/`construct`/`model` 严禁 `variant`。
4. **精准绑定分问作用域（`source_scope`, `target_scope`）与粒度守恒**：
   - `source_scope` 与 `target_scope` 必须存在于对应题目的合法分问列表中；多问综合题与单问题在 `equivalent`/`variant` 档下，多问侧必须精确绑定到实际匹配的子问（如 `"第（1）问"`），严禁粗绑 `"整题"`。
5. **反套话硬红线（V3 强制拦截）**：
   - `reason_zh` 必须严格 20–75 字，客观写出具体共同方法或**具体拒绝机制**；**严禁**使用“已核对题面、批准图与解析，当前题对没有足够一致的核心构造或任务，暂不配练。”、“两题核心方法与任务不同，暂不配练。”等复制粘贴空洞套话，也不得出现“本题/候选题/源题/目标题/前者/后者/A题/B题”等顺序代词！
   - `diff_zh` 必须严格采用 `本题：…；候选题：…` 双侧格式，具体写出两侧核心差异。
6. **对称原型与 `directed` 标记（V3 扩展）**：
   - V3 原型精判模式下，默认每组题对仅判一次对称无向关系（`directed: false`），Rust 查询层与图谱读取时自动对称解析（互换 `source_scope ↔ target_scope`）。
   - **仅当**存在真实不对称边界（高年级→低年级单向巩固、16↔17章正逆运算、局部小问→综合大题单向铺垫）时显式设 `directed: true`（并按需填写反向 `reverse_tier`/`reverse_reason_zh`/`reverse_diff_zh`）。
7. **保持四档严格校准**：
   - **`equivalent`（等价母题/近乎同型）**：条件结构、核心解法步骤、目标类型几乎完全一致（仅改数字/字母/少量表述），可直接互换作为课堂同型例题/反馈题。通常占比很低（~1%–5%）。
   - **`variant`（核心同型变式，默认可配练）**：共享同一核心数学模型/构造路线与一致的解题主方法，仅在情境包装、辅助小步、问法形式或数据维度上有合理变式，最适合“类题巩固/变式训练”。
   - **`related`（相关进阶/拓展参考，不进默认配练）**：共享部分关键知识点或前置步骤，但核心目标不同、跨学段/跨方法迁移幅度较大、或属于前置基础/综合拔高关系。
   - **`reject`（不配练）**：表面词频/章节相似但核心构造、核心方法或考查点不同，配练会误导课堂练习方向；理由必须写明具体差异。

## 2. 输出 JSON 格式（严格对齐 `retrieval.edges.schema.json`）

```json
{
  "format": "math-bank-edges",
  "version": 1,
  "entries": [
    {
      "source_key": "<源题 source_key>",
      "source_scope": "整题",
      "target_key": "<候选题 source_key>",
      "target_scope": "整题",
      "tier": "variant",
      "reason_zh": "共同解法：简明说明为何属于该档（15-80字，不得为空）。",
      "diff_zh": "本题：... 候选题：...",
      "source_digest": "<从 documents[source_id].content_digest 原样拷贝>",
      "source_asset_hashes": { "<原样拷贝>" : "<原样拷贝>" },
      "target_digest": "<从 documents[target_id].content_digest 原样拷贝>",
      "target_asset_hashes": { "<原样拷贝>" : "<原样拷贝>" },
      "judged_at": "2026-12-07",
      "provenance": "全库 V2 离线候选精判；核读源题/候选题面、批准图与自检解析，按共同解题路线判断，非教师审核；top12"
    }
  ]
}
```

### 硬性格式要求
- 不得漏判分片中任何 `(source_id, candidate_id)` 对（每个源题的每个候选至少产出 1 条有向边；不可自环 `source_key == target_key`；不可重复 `(source_key, source_scope, target_key, target_scope)`）。
- `source_scope` / `target_scope` 必须是该题实际存在的作用域（见 `documents[id]` 中的 `parts[].scope` 或 `"整题"`）。
- `reason_zh` 必须具体写明共同解法或拒绝理由（严禁空字符串或敷衍套话），`diff_zh` 须写明两题差异。
- 严禁修改源代码或数据库；只写入指派的输出文件。

## 3. 交付前必跑原生自检命令
```powershell
D:\Lab\1\dev-runtime\feichang-math.exe retrieval edges-validate --sidecar <OUT_JSON> --data-dir <隔离工作区>
```
必须返回退出码 0 后再发 `worker_done`。

概念题防火墙：definition / recall_properties 的概念填空或辨析与实作计算、证明之间，任一方向最高 related。先按 source_scope、target_scope 取实际分问目标。粒度守恒：整题综合多点作图或综合大题与窄单点、单步题禁止判作默认 variant 或 equivalent；仅在双方精确分问范围及核心任务均匹配时给高档。所有有向候选均须精判，edges-validate 必须零报错。

## 4. 新课程包与存量补边（`run_package_v2.py`）增量契约
- `run_package_v2.py` 在隔离克隆全库 `W` 上执行一次全库 `candidates --top-k 12`，同时拆出 **New→All（Plan A）** 与 **Old→New（Plan B）** 有向计划；逻辑主键为四元组 `K=(source_key, source_scope, target_key, target_scope)`，绝不自动清空或覆写非目标老边。
- 反向镜像复用仅作用于 Plan B 中绑定一致、非 `related`、理由方向中性（无 `本题/候选题/更难/先学/进阶` 等方向词）、差异严格符合 `本题：…；候选题：…` 且通过全库概念防火墙与跨学段/16-17/单多问校验的逆边；其余一律独立精判。
- 发布阶段同步产出三件套：
  - `package_edges_v1.json`：全库双向增量（`N→N + N→O + O→N`），供已含外部老题端点的接收库导入；
  - `package_edges_internal_v1.json`：仅包内 `N→N` 子集，供空白库/独立单包导入（与前者**二选一**，不可叠加）；
  - `package_edges_dependencies.json`：列出全部外部老题端点及绑定摘要（非 Rust sidecar，禁止传给 `edges-import`）。
- 存量单包仅补边使用 `plan --mode edges-only --course-id <id>`（或 `--existing-source-keys <file>`），默认只补缺不覆盖既有 `K`，且严格验证 `questions`/`retrieval_profiles`/`solution_drafts` 零改写。
