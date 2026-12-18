# 数学题库 V2 标准答案编写规范（原生 Rust 校验器 0 告警版）

所有输出将直接送入本项目原生校验器 `feichang-math.exe retrieval validate` 检查，必须同时满足全部硬门禁与 0 体例告警。

## 1. 外层结构与分问标号
- **选择题、填空题**：必须写 `<div class="answer-key"><p>最终答案</p></div><div class="answer-solution">...</div>`。
  - 选择题 `.answer-key` 只写选项字母（如 `<p>D</p>`）；`.answer-solution` 末段写 `<p>故选 D.</p>`。
  - 图形/标志辨析选择题（轴对称、中心对称、旋转、三视图、展开图等）**必须逐项核对真实题图**，严禁凭直觉对干扰项断言题干未问的附加性质（例如仅问“轴对称图形”时，除非已逐笔核实外轮廓与内部全部线条/字母绕中心旋转 180° 完全重合，否则严禁称其为“中心对称图形”；未问中心对称时直接写“找不到对称轴，不是轴对称图形”）。
  - 填空题多空用全角分号 `；` 隔开，多解用 `或` 连接。
- **解答题、综合题**：只写 `<div class="answer-solution">...</div>`（不要 `.answer-key`）。
- **开头禁止重复标题**：正文直接以 `解：`、`证明：` 或 `作法：` 开头，禁止出现 `参考答案`、`答案：`、`解析：`、`本题考查`、`解题思路`、`易错点`、`方法总结` 或任何审核元话术。
- **分问标号严格一致**：源题有 `（1）`、`（2）`、`（3）` 或其下 `①`、`②` 时，解析正文必须原样保留全部对应标号，不得省略或合并。
- **克制且等价难度的一题多解**：仅当某题（或某小问）确实存在**难度与步骤量相近、均符合当前学段课标教学价值**的不同解法时，按需提供 2 种、3 种（不人为限制为 2 种）解法，用独立段落 `<p>方法一：...</p>`、`<p>方法二：...</p>`、`<p>方法三：...</p>` 清晰区分；**严禁为普通计算、常规证明、常规选择/填空题或单一最优解最简洁的题硬凑多解**（不得加入绕远、繁琐、超纲或仅换字母/运算顺序的伪多解）。
- **段落长度**：单个 `<p>` 的非空白字数严格控制在 **120 字以内**（校验器红线 150 字），多步推导按步骤拆成独立 `<p>`。

## 2. Presentation MathML 精确规范（严禁 LaTeX 命令与 HTML sup/sub）
- 每个公式用 `<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow>...</mrow></math>` 包裹。
- **单字母 `<mi>` 铁律**：每个变量或几何点名**必须独占一个 `<mi>`**！
  - 正确：线段 `<mi>A</mi><mi>B</mi>`、角 `<mo>∠</mo><mi>B</mi><mi>A</mi><mi>C</mi>`、三角形 `<mo>△</mo><mi>A</mi><mi>B</mi><mi>C</mi>`、单项式 `<mn>2</mn><mi>x</mi><mi>y</mi>`。
  - 错误（会触发告警）：`<mi>AB</mi>`、`<mi>ABC</mi>`、`<mi>xy</mi>`。
  - 仅正体函数/缩写/单位允许 `<mi mathvariant="normal">Rt</mi>`、`<mi mathvariant="normal">cm</mi>` 等（也可将中文单位或 `Rt` 放 `<mtext>Rt</mtext>`）。
- **符号必须放 `<mo>` 并使用规范字符**：
  - 减号/负号必须用 Unicode 真减号 `−`（U+2212），禁止 ASCII `<mo>-</mo>`。
  - 角度必须用 `<mn>30</mn><mo>°</mo>`（U+00B0），禁止 `<msup><mn>30</mn><mo>∘</mo></msup>`。
  - 几何符号：`<mo>∠</mo>`、`<mo>⊥</mo>`（禁止 `⟂`）、`<mo>△</mo>`、`<mo>≌</mo>`（全等用 `≌`）、`<mo>∽</mo>`、`<mo>∥</mo>`、撇号 `′`。
- **双子节点铁律**：`<msup>`、`<msub>`、`<mfrac>` 必须**恰有 2 个元素子节点**；带括号整体的幂次**必须把整对括号放进 `<mrow>` 作底数**，写为 `<msup><mrow><mo>(</mo><mi>x</mi><mo>−</mo><mn>1</mn><mo>)</mo></mrow><mn>2</mn></msup>`，**严禁把 `<msup>` 只挂在孤立右括号 `)` 上**（如禁止 `<mo>(</mo><mi>x</mi><mo>−</mo><mn>1</mn><msup><mo>)</mo><mn>2</mn></msup>`）。
- **括号平衡铁律**：所有 `()`、`[]`、`{}`（含跨公式与中文括号）必须严格成对闭合（仅方程组/不等式组/全等条件组左侧单大括号例外，且**必须显式带 `form="prefix"`**，写为 `<mo stretchy="true" fence="true" form="prefix">{</mo><mtable columnalign="left">...</mtable>`）。

## 3. 句末标点、递等式、证明与验根
- **句末标点铁律**：全文句末**一律使用英文实心句点 `.`**，**严禁出现空心中文句号 `。`**！
- **递等式 / 因式分解 / 化简求值**：首行写 `原式 = ...`，后续每一步等价变形另起 `<p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo>...</mrow></math></p>`（末步后加 `.`）。
- **几何证明与推理**：涉及 `证明：` 或 `≌`/`∥` 推导时，必须把条件段（含 `∵` 不含 `∴`）和结论段（含 `∴` 不含 `∵`）分别写成独立 `<p>`；全等判定优先采用三行左大括号 `<mtable columnalign="left">` 并注明依据如 `（SAS）`、`（ASA）`、`（AAS）`、`（SSS）`、`（HL）`。
- **分式方程与实际应用题**：分式方程（含含参分式方程、分式方程应用题）的**每一相关小问**都必须另起独立段落 `<p>检验：...</p>`，显式核对**最简公分母非零**（如 `x(x+m)≠0`）及是否符合原方程/实际题意；**实际应用题最终作答必须独立成段 `<p>答：...</p>`**，严禁把 `∴ ...` 结论并入 `检验：` 同一段末尾或省略 `答：`。

## 4. 教材插图（几何辅助线必配图、多槽位与完整打印元数据）

严禁模型手写 `<svg>`。凡作图题，或**任何几何题（含选择题、填空题、解答题）的解析中涉及添加辅助线**（作高/作垂线/连接辅助线段/延长线段/取中点连线/作平行线/标出动点并连线等），**必须**在对应小问或对应解法的插图位置放置精确命名的占位注释：`<div class="answer-figure"><!--TIKZ:<stem>--></div>`。
- 单图题 `<stem>` 默认写 `q<qid>`（如 `<!--TIKZ:q123-->`）。
- 同一题不同小问若各自有独立可阅读的图，**优先拆分为多个独立占位**（如 `q123_p1`、`q123_p2`），分别放在各自小问解析位置，严禁强行拼成一张合图丢到题首。仅强关联对照、共享坐标/跨图连线或同问多情形并列图保留单张组合图。
- 同一题（或同一小问）给出多种解法且使用了**不同的辅助线**时，**每种带辅助线的解法必须分别配独立槽位**（如 `q123_m1`、`q123_m2` 或 `q123_p1_m1`、`q123_p1_m2`），严禁漏配图或让不同辅助线共用一张图。
- **`scope` 严格对齐源题分问**：`figure_specs[].scope` 必须填写源题作用域（`整题` 或 `第（1）问` 等 `scopes_hint` 中的值），**不要填 `方法一`/`方法二`**；多解法归属通过 `stem`/`slot` 命名与 `description` 说明。

批次 JSON 顶层添加 `"figure_specs"` 数组，每幅插图一条规格，且与 `<!--TIKZ:<stem>-->` 槽位严格一一对应：
```json
{
  "stem": "q123_p1",
  "qid": 123,
  "scope": "第（1）问",
  "kind": "construction",
  "role": "composite",
  "complexity": "standard",
  "panel_grid": { "rows": 1, "columns": 2 },
  "description": "详细几何对象、朝向、点名、弧/虚线/直角框与网格范围说明"
}
```
- `kind` 选 `construction`、`grid`、`coordinate`、`auxiliary` 之一。
- `role` 必须显式填写 `diagram`、`grid`、`composite`、`flowchart` 之一：
  - 数格、格点反射/平移/旋转坐标等需看清网格时填 `grid`；
  - 单张图内含多幅独立子图（如 `①②`、`(1)(2)` 并列或 `2×2` 棋盘/拼图划分）必须填 `composite`，**同时必须成对提供 `panel_grid: {"rows": R, "columns": C}`（1–16 正整数且 `R×C ≥ 2`）**；
  - 连续流程或整体推导框图填 `flowchart`（若填 `panel_grid` 仅允许 `1×1`）。
- `complexity` 按图内最复杂单幅子图的阅读细节填写 `simple`、`standard`、`complex`（不得因子图数量多自动加级）。
- 确有物理尺寸要求时才填写 `width_mm`（`5..=175`），否则省略由排版引擎按角色与复杂度定尺。

本机 LaTeX/TikZ 制图代理依据原题图、`answer_html` 和 `figure_specs` 统一编译、目检，经 `tikz_svg_flattener.py` 按验证后的 `figure_spec` 生成 `data-print-role`、`data-print-complexity` 及（组合图必备的）`data-print-panel-rows`/`data-print-panel-columns`，再由 `02c_embed_wave_tikz.py` 按槽位精确回填并执行嵌图后原生 `retrieval validate` 校验（目标 0 `style_warnings`）。

## 5. 新课程包总控（`run_package_v2.py`）盲解与审批补充约定
- 远端求解批次 JSON 仅输出 `qid`、`source_key`、`answer_html`、`scope_conclusions`、`self_check`（及可选 `no_figure_reason`）与顶层 `figure_specs[]`；**严禁在远端输出填写 `origin`、`verification`、`binding_mode`、`profile_revision`、`status`、`reasons`、`provenance`**（上述字段统一由本机 `package_content.py` 在盲解封存 `private/blind.lock.json` 与参考对照后签定）。
- 图稿审批按单图哈希（编译键 `C` 与审阅键 `V`）经 `run_package_v2.py approve-figures --review <patch.json>` 签收，未批通过不得生成可交付的 `answers_ready.json`；退回个别图重绘时仅重编重审对应图，其余已批图自动保留。
- 嵌图完成后先在 `READY` 阶段执行严格 0 告警 `validate-ready`（检查正文/MathML/SVG/体例），再在 Stage 3 分类完成后对真实 `status: "usable"` 完整 sidecar 执行第二次原生 0 告警校验与双次幂等导入。
