# V2/V3 极简模型归属（Classification）作业规范

> **Retrieval V3 动态词表与精审说明**：通用制包流水线 [run_package_v2.py](run_package_v2.py)（`package_content.py`）支持从克隆工作库动态导出全六册全部 333 个 `curriculum_nodes`（过滤掉不可教学的 `edition`/`volume` 节点）、**120 个原子核心模型**（`content/retrieval.models.seed.json` v2）、**34 个受控 `taxonomy_intents`**、**60 个微观技法标签 `technique_tags`** 与 **14 个教材锚点**，并支持按课程包册次裁剪微词表（~6–10 KB，含紧邻前置册次）。
> - 支持 4 大领域：`geometry | algebra | statistics | mixed`（仅 `status != "usable"` 时允许 `unknown`）。
> - 支持 20 个规范化 `goal`（`find_*` 归并为裸名 `length/angle/area/perimeter/coordinate`，`max/min*` 归并为 `extremum`，`factor_identity` 归并为 `factor`），V3 `usable` 题目的规范化 `goal` 必须命中对应模型的 `allowed_goals`。
> - 支持 `parts[].technique_tags`（0–6 个）、`parts[].part_curriculum_nodes`（多问按分问隔离学段/章节）与 `parts[].attribution_source`（`local_rule | llm_inline | llm_audit | manual`）。
> - **预检告警强制门禁（`preflight_audit`）**：凡卡片附带 `预检告警（preflight_audit）` 的题目，必须逐条核实硬/软告警；若确认存在题干残缺、图题矛盾、条件漏印或解答硬错，**严禁**标 `usable`，必须降级为 `needs_review` 并写明具体 `reasons`！
> - 下方历史八上/八下子表与 `ro_ws` 路径仅作历史 2,160 题分波留档；实际作业以本批附带的动态词表 `classify_catalog_scoped.md` / `classify_catalog_dynamic.md` 为唯一真理源。

本规范用于将已通过原生校验的题库答案归属为 **V2 极简检索描述（`version: 2`, `semantic_version: 2`, `quality_version: 1`）**，输出将直接合并进 累积题库并经 `feichang-math.exe retrieval validate --data-dir D:\Lab\1\qa\v2_full_2160\work\ro_ws` 全量校验。

## 1. 严格禁止事项
- **严禁修改 `answer_html`（`solution_draft.html`）**，除非原题存在明确硬错误且你在报告中单独列明；原则上原封不动拷贝分片输入里的 `answer_html` 与所有绑定字段（`source_key`, `expected_revision`, `content_digest`, `asset_hashes`, `answer_digest`）。
- **严禁修改项目源代码或正式数据库**；只向你被指派的输出路径写入 JSON 结果文件。
- **凡 `approved_images` 非空的几何/拼图/图标题，必须真实查看全部批准原题图（PNG）后再归属模型与写 `solution_summary`**，严禁凭文字猜测或沿用未在实图中核实的性质（如将非中心对称图标误称“中心对称干扰项”）。
- **教材节点须核准人教版实际节次**：如八下“最简二次根式”概念与化简归属 `pep:8b:19.2`（若兼考 $\sqrt{a^2}=|a|$ 可并标 `pep:8b:19.1`），八上十字相乘法 $x^2+(p+q)x+pq$ 可补标 `pep:8a:ch17:reading0`。
- 严禁把 `self_checked` 谎称为教师审核（`provenance` 须明确注明为离线 AI 归属自检，非教师审核）。

## 2. 每题输出结构（严格对齐 Rust `Profile` + `#[serde(deny_unknown_fields)]`）

最外层文件必须是合法 UTF-8 JSON：
```json
{
  "format": "math-bank-retrieval",
  "version": 2,
  "entries": [
    {
      "source_key": "<原样拷贝>",
      "expected_revision": 7,
      "binding_mode": "content",
      "profile_revision": 1,
      "semantic_version": 2,
      "quality_version": 1,
      "content_digest": "<原样拷贝>",
      "asset_hashes": { "<原样拷贝>" : "<原样拷贝>" },
      "answer_digest": "<原样拷贝>",
      "status": "usable",
      "domain": "algebra | geometry",
      "curriculum_nodes": ["pep:8a:17.1"],
      "parts": [
        {
          "scope": "整题",
          "goal": "factor",
          "model_id": "factorization",
          "secondary_models": [],
          "solution_summary": "一句具体说明本题核心解法路线与关键步骤的中文摘要（15-80字，不超过400字）。",
          "anchors": [],
          "taxonomy_intents": []
        }
      ],
      "reasons": [],
      "solution_draft": {
        "html": "<原样拷贝 answer_html>",
        "origin": "no_reference_solve",
        "verification": "self_checked"
      },
      "provenance": "全库 V2 离线归属：基于Gemini Neon自检解析，逐题核读全部pages与批准题图后判定教材节点及核心模型；非教师审核。"
    }
  ]
}
```
注意：`entities`、`facts`、`anchors`（顶层）、`parts[].conditions`、`parts[].routes` 均可省略（Rust `normalize_input` 自动补空数组）。不要添加 schema 未定义的字段！

## 3. 允许取值枚举（必须严格命中，否则原生校验报错）

### 3.1 `parts[].scope`
- 严格对照分片中的 `required_scopes_hint` 及原题 `pages` HTML 中的显式分问（如 `"整题"`，或 `"第（1）问"`、`"第（2）问"`，或 `"第（1）问·①"` 等）。
- 每一个显式分问都必须在 `parts` 中有唯一对应的条目（不可重复、不可遗漏）。

### 3.2 `parts[].goal`（V3 20 个规范化取值；V2 兼容别名会自动规范化）
- 量化/运算（10）：`"calculate"`, `"solve"`, `"factor"`, `"parameter"`, `"domain"`, `"length"`, `"angle"`, `"area"`, `"perimeter"`, `"coordinate"`
- 最值优化（2）：`"min_path"`, `"extremum"`
- 证明与作图（2）：`"prove"`, `"construct"`
- 建模应用（1）：`"model"`
- 概念与辨析防火墙（4）：`"definition"`, `"recall_properties"`, `"recognize"`, `"judge_true_false"`
- 非可用兜底（1）：`"unknown"`（`status == "usable"` 时严格禁止）
（别名归并：`find_length/angle/area/perimeter/coordinate` → 裸名；`max/maximize/min/minimize/min_area/min_perimeter` → `extremum`；`factor_identity` → `factor`。）

### 3.3 `parts[].model_id` 与 `secondary_models`（见 `D:\Lab\1\content\retrieval.models.seed.json`）
| 模型 ID | 领域 | 名称 | 建议章节 |
|---|---|---|---|
| coordinate_reflection | geometry | 坐标轴对称求坐标 | 14, 15, 20, 21 |
| reflection_shortest | geometry | 单直线反射最短路径 | 14, 15, 20, 21 |
| double_reflection_shortest | geometry | 两边界反射最短路径 | 14, 15, 20, 21 |
| translation_bridge | geometry | 平移消去定长段求最短路径 | 14, 15, 20, 21 |
| surface_unfolding | geometry | 立体侧面展开最短路 | 14, 15, 20, 21 |
| folding_pythagoras | geometry | 折叠保距与勾股方程 | 14, 15, 20, 21 |
| distance_pythagoras | geometry | 坐标或网格距离 | 14, 15, 20, 21 |
| pythagoras_converse | geometry | 勾股逆定理判直角 | 14, 15, 20, 21 |
| pythagoras_cases | geometry | 未指斜边的勾股分类 | 14, 15, 20, 21 |
| pythagoras_application | geometry | 梯子旗杆等勾股应用 | 14, 15, 20, 21 |
| altitude_pythagoras | geometry | 作高分解直角三角形 | 14, 15, 20, 21 |
| hl_congruence | geometry | 斜边直角边全等 | 14, 15, 20, 21 |
| congruence_criteria | geometry | 三角形全等判定辨析 | 14, 15, 20, 21 |
| congruence_correspondence | geometry | 全等三角形对应元素 | 14, 15, 20, 21 |
| aas_perpendiculars | geometry | 一线三垂直全等转化 | 14, 15, 20, 21 |
| median_extension | geometry | 倍长中线构造全等 | 14, 15, 20, 21 |
| rotation_congruence | geometry | 旋转拼接全等 | 14, 15, 20, 21 |
| cut_extend_congruence | geometry | 截长补短构造全等 | 14, 15, 20, 21 |
| midpoint_aas | geometry | 中点两侧平行或垂线全等 | 14, 15, 20, 21 |
| perpendicular_bisector | geometry | 垂直平分线保距转化 | 14, 15, 20, 21 |
| angle_bisector_distance | geometry | 角平分线到边等距 | 14, 15, 20, 21 |
| angle_bisector_test | geometry | 等距判定角平分线 | 14, 15, 20, 21 |
| isosceles_angles | geometry | 等腰三角形角度关系 | 14, 15, 20, 21 |
| isosceles_cases | geometry | 腰底或顶底角分类讨论 | 14, 15, 20, 21 |
| isosceles_axis | geometry | 等腰三线合一 | 14, 15, 20, 21 |
| equilateral_properties | geometry | 等边三角形性质 | 14, 15, 20, 21 |
| isosceles_parallel | geometry | 角平分线与平行推出等腰 | 14, 15, 20, 21 |
| parallelogram_diagonals | geometry | 平行四边形对角线平分 | 14, 15, 20, 21 |
| parallelogram_properties | geometry | 平行四边形边角性质 | 14, 15, 20, 21 |
| parallelogram_test | geometry | 平行四边形判定 | 14, 15, 20, 21 |
| parallelogram_coordinates | geometry | 平行四边形顶点坐标 | 14, 15, 20, 21 |
| triangle_midline | geometry | 三角形中位线转化 | 14, 15, 20, 21 |
| midpoint_quadrilateral | geometry | 中点四边形 | 14, 15, 20, 21 |
| rectangle_properties | geometry | 矩形性质与判定 | 14, 15, 20, 21 |
| rhombus_properties | geometry | 菱形性质与判定 | 14, 15, 20, 21 |
| square_properties | geometry | 正方形性质与判定 | 14, 15, 20, 21 |
| symmetry_concepts | geometry | 轴对称定义与性质辨析 | 14, 15, 20, 21 |
| symmetry_construction | geometry | 轴对称作图 | 14, 15, 20, 21 |
| paper_folding_holes | geometry | 折纸穿孔与展开 | 14, 15, 20, 21 |
| triangle_inequality | geometry | 三角形三边关系 | 14, 15, 20, 21 |
| angle_chasing | geometry | 三角形内外角计算 | 14, 15, 20, 21 |
| area_transformation | geometry | 等底等高与面积转化 | 14, 15, 20, 21 |
| geometry_statements | geometry | 几何命题真假辨析 | 14, 15, 20, 21 |
| polynomial_operations | algebra | 整式运算 | 16, 17, 18, 19, 22, 23 |
| multiplication_identity | algebra | 乘法公式计算 | 16, 17, 18, 19, 22, 23 |
| area_identity | algebra | 面积拼图验证恒等式 | 16, 17, 18, 19, 22, 23 |
| factorization | algebra | 因式分解综合与应用 | 16, 17, 18, 19, 22, 23 |
| factorization_concepts | algebra | 因式分解概念与公因式辨析 | 16, 17, 18, 19, 22, 23 |
| factorization_common_factor | algebra | 提公因式法分解因式 | 16, 17, 18, 19, 22, 23 |
| factorization_diff_squares | algebra | 平方差公式分解因式 | 16, 17, 18, 19, 22, 23 |
| factorization_perfect_square | algebra | 完全平方公式分解因式 | 16, 17, 18, 19, 22, 23 |
| factorization_multi_step | algebra | 综合多步与分组十字分解 | 16, 17, 18, 19, 22, 23 |
| fraction_operations | algebra | 分式运算与化简求值 | 16, 17, 18, 19, 22, 23 |
| radical_operations | algebra | 二次根式运算 | 16, 17, 18, 19, 22, 23 |
| linear_equations | algebra | 一次方程或方程组 | 16, 17, 18, 19, 22, 23 |
| rational_equations | algebra | 分式方程与应用 | 16, 17, 18, 19, 22, 23 |
| function_graph | algebra | 函数图象与坐标关系 | 16, 17, 18, 19, 22, 23 |
| algebra_parameters | algebra | 代数恒等与参数求值 | 16, 17, 18, 19, 22, 23 |
| folding_angle | geometry | 折叠保角与角度关系 | 14, 15, 20, 21 |
| perpendicular_bisector_test | geometry | 等距判定垂直平分线 | 14, 15, 20, 21 |
| triangle_congruence | geometry | 三角形全等证明与对应量 | 14, 15, 20, 21 |
| geometry_concepts | geometry | 几何概念与定义填空 | 14, 15, 20, 21 |
| composite_unassigned | mixed | 综合或独立题型（待归属） | 14, 15, 20, 21 |
- **`secondary_models`**：0 至 2 个与 `model_id` 不同的有效具体模型 ID（绝不含 `composite_unassigned`），仅填写该分问解法中真实用到的辅助结构。
- **注意领域一致性**：若 `domain` 为 `"algebra"`，主模型 `model_id` 的领域必须为 `"algebra"` 或 `"mixed"`；若 `domain` 为 `"geometry"`，主模型必须为 `"geometry"` 或 `"mixed"`。

### 3.4 `parts[].taxonomy_intents`（显式填数组，避免隐式缺省）
仅允许以下 8 个字符串的子集（无则填 `[]`）：
- `"perpendicular_property"`（垂直平分线性质）
- `"angle_property"`（角平分线性质）
- `"angle_test"`（角平分线判定）
- `"hl"`（斜边直角边全等）
- `"congruence_test"`（三角形全等判定）
- `"isosceles_property"`（等腰/等边三角形性质或判定核心应用）
- `"parallelogram_property"`、`"parallelogram_test"`

### 3.5 八上与八下教材节点

| ID | 类别 | 代码 | 标题 |
|---|---|---|---|
| pep:8a:13.1 | section | 13.1 | 三角形的概念 |
| pep:8a:13.2 | section | 13.2 | 与三角形有关的线段 |
| pep:8a:13.2.1 | subsection | 13.2.1 | 三角形的边 |
| pep:8a:13.2.2 | subsection | 13.2.2 | 三角形的中线、角平分线、高 |
| pep:8a:13.3 | section | 13.3 | 三角形的内角与外角 |
| pep:8a:13.3.1 | subsection | 13.3.1 | 三角形的内角 |
| pep:8a:13.3.2 | subsection | 13.3.2 | 三角形的外角 |
| pep:8a:14.1 | section | 14.1 | 全等三角形及其性质 |
| pep:8a:14.2 | section | 14.2 | 三角形全等的判定 |
| pep:8a:14.3 | section | 14.3 | 角的平分线 |
| pep:8a:15.1 | section | 15.1 | 图形的轴对称 |
| pep:8a:15.1.1 | subsection | 15.1.1 | 轴对称及其性质 |
| pep:8a:15.1.2 | subsection | 15.1.2 | 线段的垂直平分线 |
| pep:8a:15.2 | section | 15.2 | 画轴对称的图形 |
| pep:8a:15.3 | section | 15.3 | 等腰三角形 |
| pep:8a:15.3.1 | subsection | 15.3.1 | 等腰三角形 |
| pep:8a:15.3.2 | subsection | 15.3.2 | 等边三角形 |
| pep:8a:16.1 | section | 16.1 | 幂的运算 |
| pep:8a:16.2 | section | 16.2 | 整式的乘法 |
| pep:8a:16.3 | section | 16.3 | 乘法公式 |
| pep:8a:17.1 | section | 17.1 | 用提公因式法分解因式 |
| pep:8a:17.2 | section | 17.2 | 用公式法分解因式 |
| pep:8a:18.1 | section | 18.1 | 分式及其基本性质 |
| pep:8a:18.1.1 | subsection | 18.1.1 | 从分数到分式 |
| pep:8a:18.1.2 | subsection | 18.1.2 | 分式的基本性质 |
| pep:8a:18.2 | section | 18.2 | 分式的乘法与除法 |
| pep:8a:18.3 | section | 18.3 | 分式的加法与减法 |
| pep:8a:18.4 | section | 18.4 | 整数指数幂 |
| pep:8a:18.5 | section | 18.5 | 分式方程 |
| pep:8a:ch13 | chapter | 13 | 三角形 |
| pep:8a:ch13:activity1 | activity |  | 数学活动 |
| pep:8a:ch13:reading0 | reading |  | 阅读与思考：为什么要证明 |
| pep:8a:ch13:summary2 | summary |  | 小结 |
| pep:8a:ch14 | chapter | 14 | 全等三角形 |
| pep:8a:ch14:activity2 | activity |  | 数学活动 |
| pep:8a:ch14:history1 | history |  | 图说数学史：公理化方法 |
| pep:8a:ch14:summary3 | summary |  | 小结 |
| pep:8a:ch14:technology0 | technology |  | 信息技术应用：探究三角形全等的条件 |
| pep:8a:ch15 | chapter | 15 | 轴对称 |
| pep:8a:ch15:activity1 | activity |  | 数学活动 |
| pep:8a:ch15:exploration0 | exploration |  | 探究与发现：三角形中边与角之间的不等关系 |
| pep:8a:ch15:summary2 | summary |  | 小结 |
| pep:8a:ch16 | chapter | 16 | 整式的乘法 |
| pep:8a:ch16:activity1 | activity |  | 数学活动 |
| pep:8a:ch16:reading0 | reading |  | 阅读与思考：杨辉三角 |
| pep:8a:ch16:summary2 | summary |  | 小结 |
| pep:8a:ch17 | chapter | 17 | 因式分解 |
| pep:8a:ch17:activity1 | activity |  | 数学活动 |
| pep:8a:ch17:reading0 | reading |  | 阅读与思考：x²+(p+q)x+pq型式子的因式分解 |
| pep:8a:ch17:summary2 | summary |  | 小结 |
| pep:8a:ch18 | chapter | 18 | 分式 |
| pep:8a:ch18:activity1 | activity |  | 数学活动 |
| pep:8a:ch18:reading0 | reading |  | 阅读与思考：容器中的水能倒完吗 |
| pep:8a:ch18:summary2 | summary |  | 小结 |
| pep:8a:practice23 | integrated_practice |  | 确定匀质薄板的重心位置 |
| pep:8a:practice94 | integrated_practice |  | 最短路径问题 |
| pep:8b:19.1 | section | 19.1 | 二次根式及其性质 |
| pep:8b:19.2 | section | 19.2 | 二次根式的乘法与除法 |
| pep:8b:19.3 | section | 19.3 | 二次根式的加法与减法 |
| pep:8b:20.1 | section | 20.1 | 勾股定理及其应用 |
| pep:8b:20.2 | section | 20.2 | 勾股定理的逆定理及其应用 |
| pep:8b:21.1 | section | 21.1 | 四边形及多边形 |
| pep:8b:21.2 | section | 21.2 | 平行四边形 |
| pep:8b:21.2.1 | subsection | 21.2.1 | 平行四边形及其性质 |
| pep:8b:21.2.2 | subsection | 21.2.2 | 平行四边形的判定 |
| pep:8b:21.2.3 | subsection | 21.2.3 | 三角形的中位线 |
| pep:8b:21.3 | section | 21.3 | 特殊的平行四边形 |
| pep:8b:21.3.1 | subsection | 21.3.1 | 矩形 |
| pep:8b:21.3.2 | subsection | 21.3.2 | 菱形 |
| pep:8b:21.3.3 | subsection | 21.3.3 | 正方形 |
| pep:8b:22.1 | section | 22.1 | 函数的概念 |
| pep:8b:22.2 | section | 22.2 | 函数的表示 |
| pep:8b:23.1 | section | 23.1 | 一次函数的概念 |
| pep:8b:23.2 | section | 23.2 | 一次函数的图象和性质 |
| pep:8b:23.3 | section | 23.3 | 一次函数与方程（组）、不等式 |
| pep:8b:23.4 | section | 23.4 | 实际问题与一次函数 |
| pep:8b:24.1 | section | 24.1 | 数据的集中趋势 |
| pep:8b:24.2 | section | 24.2 | 数据的离散程度 |
| pep:8b:24.3 | section | 24.3 | 数据的四分位数 |
| pep:8b:24.4 | section | 24.4 | 数据的分组 |
| pep:8b:ch19 | chapter | 19 | 二次根式 |
| pep:8b:ch19:activity1 | activity |  | 数学活动 |
| pep:8b:ch19:reading0 | reading |  | 阅读与思考：海伦-秦九韶公式 |
| pep:8b:ch19:summary2 | summary |  | 小结 |
| pep:8b:ch20 | chapter | 20 | 勾股定理 |
| pep:8b:ch20:activity2 | activity |  | 数学活动 |
| pep:8b:ch20:history1 | history |  | 图说数学史：数学瑰宝——勾股定理 |
| pep:8b:ch20:reading0 | reading |  | 阅读与思考：勾股定理的证明 |
| pep:8b:ch20:summary3 | summary |  | 小结 |
| pep:8b:ch21 | chapter | 21 | 四边形 |
| pep:8b:ch21:activity1 | activity |  | 数学活动 |
| pep:8b:ch21:exploration0-0 | exploration |  | 探究与发现：用多边形镶嵌平面 |
| pep:8b:ch21:exploration0-1 | exploration |  | 探究与发现：利用菱形的性质和判定进行尺规作图 |
| pep:8b:ch21:summary2 | summary |  | 小结 |
| pep:8b:ch22 | chapter | 22 | 函数 |
| pep:8b:ch22:activity1 | activity |  | 数学活动 |
| pep:8b:ch22:history0 | history |  | 图说数学史：函数概念的探索之路 |
| pep:8b:ch22:summary2 | summary |  | 小结 |
| pep:8b:ch23 | chapter | 23 | 一次函数 |
| pep:8b:ch23:activity1 | activity |  | 数学活动 |
| pep:8b:ch23:summary2 | summary |  | 小结 |
| pep:8b:ch23:technology0 | technology |  | 信息技术应用：探究函数的图象和性质 |
| pep:8b:ch24 | chapter | 24 | 数据的分析 |
| pep:8b:ch24:activity2 | activity |  | 数学活动 |
| pep:8b:ch24:reading1 | reading |  | 阅读与思考：大数据及其应用 |
| pep:8b:ch24:summary3 | summary |  | 小结 |
| pep:8b:ch24:technology0 | technology |  | 信息技术应用：利用统计软件计算统计量 |
| pep:8b:practice143 | integrated_practice |  | 音乐与数学 |
| pep:8b:practice193 | integrated_practice |  | 学生体质健康调查与分析 |

### 3.6 `parts[].anchors`（教材例题锚点，精确匹配才填，无则 `[]`）
第 15 章相关合法锚点：`A01`（14.2例1 SAS）、`A02`（14.2例6 HL）、`A03`（15.2例2 坐标轴对称作图）、`A04`（15.3.2例4 等边三角形内平行线）、`A05`（单边界最短路径）、`A06`（双边界最短路径）、`A07`（造桥选址平移）。不贴合边界时填 `[]`。

## 4. 交付前必跑原生自检命令
写完你的输出文件 `<OUT_JSON>` 后，必须运行并确认返回 `valid: true` 且 `style_warning_counts: {}`：
```powershell
D:\Lab\1\dev-runtime\feichang-math.exe retrieval validate --sidecar <OUT_JSON> --data-dir <隔离工作区>
```
如果对某题发现源题残缺或答案数学有误，不可强行标 `usable`：若确认原答有误，请在 `worker_done` 报告中明确指出题号与问题（同时按真实可判性标注 `needs_review` 并给出 `reasons`，或请协调端复核）。

分问遵循 Rust original_scopes() 的原始页面正文遍历，排除 math/svg/sup/sub 等非正文节点，按顺序识别分问并跳过对前问的引用。细分按合法父问使用 第（1）问·①。周末作业的 domain 是初筛提示，逐题根据实际解法修订。概念定义用 definition，回忆性质用 recall_properties，应用性质进行计算或证明则按实际目标标注。
