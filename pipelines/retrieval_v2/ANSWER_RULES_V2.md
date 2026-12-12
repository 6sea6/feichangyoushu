# 数学题库 V2 标准答案编写规范（原生 Rust 校验器 0 告警版）

所有输出将直接送入本项目原生校验器 `feichang-math.exe retrieval validate` 检查，必须同时满足全部硬门禁与 0 体例告警。

## 1. 外层结构与分问标号
- **选择题、填空题**：必须写 `<div class="answer-key"><p>最终答案</p></div><div class="answer-solution">...</div>`。
  - 选择题 `.answer-key` 只写选项字母（如 `<p>D</p>`）；`.answer-solution` 末段写 `<p>故选 D.</p>`。
  - 填空题多空用全角分号 `；` 隔开，多解用 `或` 连接。
- **解答题、综合题**：只写 `<div class="answer-solution">...</div>`（不要 `.answer-key`）。
- **开头禁止重复标题**：正文直接以 `解：`、`证明：` 或 `作法：` 开头，禁止出现 `参考答案`、`答案：`、`解析：`、`本题考查`、`解题思路`、`易错点`、`方法总结` 或任何审核元话术。
- **分问标号严格一致**：源题有 `（1）`、`（2）`、`（3）` 或其下 `①`、`②` 时，解析正文必须原样保留全部对应标号，不得省略或合并。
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
- **双子节点铁律**：`<msup>`、`<msub>`、`<mfrac>` 必须**恰有 2 个元素子节点**（如 `<msup><mrow><mo>(</mo><mi>x</mi><mo>−</mo><mn>1</mn><mo>)</mo></mrow><mn>2</mn></msup>`）。
- **括号平衡铁律**：所有 `()`、`[]`、`{}`（含跨公式与中文括号）必须严格成对闭合（仅方程组/全等条件组左侧单大括号 `<mo stretchy="true" fence="true" form="prefix">{</mo><mtable columnalign="left">...</mtable>` 例外）。

## 3. 句末标点、递等式、证明与验根
- **句末标点铁律**：全文句末**一律使用英文实心句点 `.`**，**严禁出现空心中文句号 `。`**！
- **递等式 / 因式分解 / 化简求值**：首行写 `原式 = ...`，后续每一步等价变形另起 `<p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo>...</mrow></math></p>`（末步后加 `.`）。
- **几何证明与推理**：涉及 `证明：` 或 `≌`/`∥` 推导时，必须把条件段（含 `∵` 不含 `∴`）和结论段（含 `∴` 不含 `∵`）分别写成独立 `<p>`；全等判定优先采用三行左大括号 `<mtable columnalign="left">` 并注明依据如 `（SAS）`、`（ASA）`、`（AAS）`、`（SSS）`、`（HL）`。
- **分式方程**：必须另起独立段落 `<p>检验：...</p>`，核对最简公分母非零及回代原方程。

## 4. 教材插图

严禁模型手写 `<svg>`。凡作图题或需要辅助线插图的题，在 answer_html 的插图位置放 `<div class="answer-figure"><!--TIKZ:q<qid>--></div>`，把 <qid> 替换为实际题号。

批次 JSON 顶层添加 `"figure_specs": [{"stem":"q<qid>","qid":123,"kind":"construction","description":"详细几何对象、朝向、点名、弧/虚线/直角框与网格范围说明"}]`。kind 选 construction、grid、coordinate、auxiliary 之一，每题一个图稿，多子图在同一图稿分区写明。

本机 LaTeX/TikZ 制图代理依据原题图、answer_html 和 figure_specs 统一编译、目检，再压平 SVG 回填。图形依赖点与尺规弧使用真实构造，遵守教材线宽及标注约定。
