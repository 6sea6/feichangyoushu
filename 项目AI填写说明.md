# 交给外部 AI 的内容填写说明

本项目是本机数学题库。请按下文填写用户从程序导出的 JSON 文件。程序本身不连接模型，不保存模型密钥。你的任务是补充已有题目的教学内容，所有结果须由教师在程序中逐题核对后保存。

## 给用户的操作步骤

1. 双击根目录 [启动斐常有数.cmd](启动斐常有数.cmd) 打开应用（若需离线导出待填写模板，也可通过“组卷题篮”或题目详情导出，或使用配套 CLI）。模板包含现有内容、原题身份和当前版本。
2. 把导出的 JSON、本说明和需要查看的题图交给外部 AI。真实的小批次模板见 `content/outbox/待填写示例-原题1和2.json`，可直接用作起点；版本如已变化，请重新导出。
3. 让 AI 将填写后的 UTF-8 JSON 保存为 `content/inbox/填写结果.json`。该目录只是文件存放位置，程序不会自动读取、执行或导入。
4. 在“内容填写”手动选择结果 JSON，点击“上传并预览”。对照原题、图片和逐字段变化，逐题勾选内容确认，全部题目确认后保存。错误文件、版本冲突、过期预览均须修正或重新导出再上传。

## 可直接复制给 AI 的提示语

> 请读取附件中的题库 JSON 和《项目AI填写说明.md》，仅填写已有题目的 knowledge、methods、difficulty、answer_html、latex、notes。保持 id、expected_revision、source_key、stem_html、pages 原样；不得增加题目或审核字段。结合所有续页与题图核对条件，独立验算答案；看不清或无法确定的内容保持原值或留空，在 notes 说明需要人工核对的具体原因，禁止猜测。请输出符合 content/schema.json 的纯 UTF-8 JSON，保存到本项目 content/inbox/填写结果.json。不要直接修改数据库，不运行来源课件脚本。

## 给 AI 的填写规则

- 先读模板。顶层仅允许 `format: "math-bank-content"`、`version: 1`、`questions`。保持导出题号不变，每题只出现一次；只支持现有题，不创建新 ID。
- `id`、`expected_revision`、`source_key` 必填且不可改。`stem_html`、`pages` 可原样保留，或从输出中省略；若保留必须逐字保持相同。不得重新序列化其中的 HTML、改变页顺序、裁剪题图、丢失图片或变更题干条件。题目标题字段已移除，不得提交 `title`。
- 仅可写 `knowledge`（知识点字符串数组）、`methods`（解题方法字符串数组）、`difficulty`（1基础、2较易、3中等、4提高、5综合）、`answer_html`（参考答案和关键步骤）、`latex`（公式原稿）、`notes`（易错提醒与待核对事项）。允许只提交部分可写字段，至少一个；省略的字段保持原值，空字符串或空数组代表明确清空该字段。难度3在初始库只是默认值，须依据题目判定；无法判定时保持原值并说明。
- 禁止 `reviewed`、`answer_reviewed`，以及模型配置、命令、脚本和其他扩展字段。审核状态由用户在程序中操作；AI 不能替教师审批。
- 原题图片 `/assets/<哈希>.<扩展名>` 对应当前工作区 `<工作区>/assets/<哈希>.<扩展名>`（本机开发工作区为 `dev-runtime/test-data/workspace/assets/`；自定义数据目录时对应该目录的 `assets/`）。可只读查看原图，不能运行来源 HTML 的脚本。全部续页都属于同一道题，必须结合查看。仅取得 JSON 并不表示看到了图片，不能依据图片文件名推断题目。
- 原图模糊、条件缺失、题意多解或无法可靠作答时，不能编造答案或条件。保留已有答案，或在原本无答案时保持 `answer_html: ""`；在 `notes` 精确注明例如“第2页图中字母看不清，需教师核对”。禁止把猜测写成确定结论。
- 答案可使用安全 HTML（例如 p、ol、li、table、sub、sup、MathML）；推荐公式使用 `$...$`、`$$...$$`、`\(...\)` 或 `\[...\]`，程序在本地转为 MathML。JSON 源文件中每个反斜杠应写成两个反斜杠 `\\`；例如下面的可复制片段表示公式源码 `\frac{1}{2}`。`latex` 保存纯公式源文本。不要插入脚本、事件属性、style、外链或网络图片；外部图像引用须指向已经导入的本地 `/assets/` 文件，作图也可使用安全静态内联 SVG。
- 不修改 data、原课件、程序或 schema，不直接调用保存 API，不执行 JSON 中的文本。只输出填写文件。可以从模板中挑选一个完整子集分批提交，但不得新增题。

## 格式与保存限制

```json
{"answer_html": "<div class=\"answer-key\"><p>$\\frac{1}{2}$</p></div>", "latex": "\\frac{1}{2}"}
```

格式定义与字段长度见 `content/schema.json`。最多2000题，文件最大16MB，UTF-8（可有BOM）。不允许重复 JSON 键、重复题号、重复标签、非有限数值或未知字段。`content/examples/` 是虚构格式演示，示例 ID 不属于正式题库，不能直接导入。

预览有效30分钟；服务重启、题目版本变化或恢复备份后须重新上传/导出。上传预览不写库。保存时整个批次一起检查版本和来源；冲突时不保存任何一题。答案无需另行核验，教师版导出直接使用题目的参考答案。

## 教材体例与八类答案范本

正式答案与 AI 草稿使用同一书写格式。内容填写仍按导入、人工审阅流程提交。使用检索包时，草稿保存在独立字段，通过审核采纳后才写入正式答案。

- 选择、填空把最终字母或结果写入 `.answer-key`，推导放入 `.answer-solution`。解答题直接从“解：”“证明：”或“作法：”开始。展示层提供参考答案标题及待审标记，正文省去重复前缀。
- 小问使用全角（1）（2），其下再用①②。一题多解须克制：仅当确有难度与步骤量相近、不超纲的不同解法时才分列 `<p>方法一：...</p>`、`<p>方法二：...</p>`，严禁为凑多解硬写绕远或伪多解。多步证明将 ∵ 和 ∴ 分别写入独立段落。全等判定用三行条件与左侧单大括号，依据写为（SAS）、（AAS）等。方程组、不等式组亦用可伸缩左括号与 `<mtable columnalign="left">`。递等式续行用 `<p class="calc-step">`。评分点可用 `<span class="score-point">`，题目既有分值与评分依据须分别保留。
- 每个变量或点名独占一个 `<mi>`。在线段 AB 中分别写 A、B。角、垂直、三角形、全等、相似和平行符号分别用正体 `<mo>∠</mo>`、⊥、△、≌、∽、∥。用 `<mtext>Rt</mtext>` 或显式正体书写函数和单位。度数用 °、负号与减号用 −、点撇号用 ′、数学解答句末用实心句点 `.`。用 mfrac、msup、msub 保留分数、幂与下标。
- 凡作图题或几何题（含选择、填空、解答）解析中涉及添加辅助线，必须配真实、离线可渲染的受管图或安全静态 SVG（制包流水线用 `<!--TIKZ:<stem>-->` 槽位）；同一题不同辅助线解法须各自配独立插图，严禁漏配或共用。填写结果中的资产引用须已存在。草稿中的制包核对意见另存审核说明。
- `retrieval validate` 返回的 `style_warnings` 按题列出类别、提示和次数，`style_warning_counts` 汇总各类发生次数。新制包以两项均为空为目标。旧包照常兼容；XML、安全标签、OMML 可转换性、题源一致性仍须通过硬校验。

### 选择

已知三角形内两角为 58°、62°，第三角的正确选项为 C。逐项判断时每个选项单独一段。

```html
<div class="answer-key"><p>C</p></div>
<div class="answer-solution">
  <p>解：第三角为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>180</mn><mo>°</mo><mo>−</mo><mn>58</mn><mo>°</mo><mo>−</mo><mn>62</mn><mo>°</mo><mo>=</mo><mn>60</mn><mo>°</mo></mrow></math>.</p>
  <p>故选 C.</p>
</div>
```

### 填空

一个内角为 80° 的等腰三角形，分顶角与底角两种情形。多空按题干顺序用全角分号隔开。

```html
<div class="answer-key"><p><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>50</mn><mo>°</mo></mrow></math> 或 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>80</mn><mo>°</mo></mrow></math></p></div>
<div class="answer-solution"><p>解：若 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>80</mn><mo>°</mo></mrow></math> 为顶角，则底角为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mfrac><mrow><mn>180</mn><mo>°</mo><mo>−</mo><mn>80</mn><mo>°</mo></mrow><mrow><mn>2</mn></mrow></mfrac><mo>=</mo><mn>50</mn><mo>°</mo></mrow></math>；</p>
<p>若 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>80</mn><mo>°</mo></mrow></math> 为底角，则另一底角也是 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>80</mn><mo>°</mo></mrow></math>，顶角为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>20</mn><mo>°</mo></mrow></math>.</p>
<p>两种情况都符合题意.</p></div>
```

### 计算、因式分解与化简求值

先提公因式，再用完全平方公式。每次等价变形另起一行。

```html
<div class="answer-solution">
  <p>解：原式 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mi>x</mi><mo>(</mo><msup><mi>x</mi><mn>2</mn></msup><mo>−</mo><mn>2</mn><mi>x</mi><mi>y</mi><mo>+</mo><msup><mi>y</mi><mn>2</mn></msup><mo>)</mo></mrow></math></p>
  <p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mi>x</mi><msup><mrow><mo>(</mo><mi>x</mi><mo>−</mo><mi>y</mi><mo>)</mo></mrow><mn>2</mn></msup></mrow></math>.</p>
</div>
```

### 方程、方程组与不等式组

分式方程验原分母并回代。不等式组应取各解集的交集。方程组或不等式组用左括号与 mtable 分行。

```html
<div class="answer-solution">
  <p>解：解方程 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mfrac><mrow><mn>1</mn></mrow><mrow><mi>x</mi><mo>−</mo><mn>1</mn></mrow></mfrac><mo>=</mo><mn>2</mn></mrow></math>，两边同乘 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>−</mo><mn>1</mn></mrow></math>，得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>1</mn><mo>=</mo><mn>2</mn><mo>(</mo><mi>x</mi><mo>−</mo><mn>1</mn><mo>)</mo></mrow></math>.</p>
  <p>整理，得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>=</mo><mfrac><mrow><mn>3</mn></mrow><mrow><mn>2</mn></mrow></mfrac></mrow></math>.</p>
  <p>检验：代入得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>−</mo><mn>1</mn><mo>=</mo><mfrac><mrow><mn>1</mn></mrow><mrow><mn>2</mn></mrow></mfrac><mo>≠</mo><mn>0</mn></mrow></math>，原方程两边均为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>2</mn></mrow></math>. 故原方程的解为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>=</mo><mfrac><mrow><mn>3</mn></mrow><mrow><mn>2</mn></mrow></mfrac></mrow></math>.</p>
</div>
```

### 几何证明与推理计算

在两三角形中，列出可核对的三组对应条件，写出判定与所需结论。

```html
<div class="answer-solution">
  <p>证明：∵ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi><mi>B</mi><mo>=</mo><mi>D</mi><mi>E</mi></mrow></math>，<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>∠</mo><mi>B</mi><mo>=</mo><mo>∠</mo><mi>E</mi></mrow></math>，<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>B</mi><mi>C</mi><mo>=</mo><mi>E</mi><mi>F</mi></mrow></math>.</p>
  <p>在 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>△</mo><mi>A</mi><mi>B</mi><mi>C</mi></mrow></math> 与 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>△</mo><mi>D</mi><mi>E</mi><mi>F</mi></mrow></math> 中，</p>
  <math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mrow><mo stretchy="true" fence="true" form="prefix">{</mo><mtable columnalign="left"><mtr><mtd><mrow><mi>A</mi><mi>B</mi><mo>=</mo><mi>D</mi><mi>E</mi></mrow></mtd></mtr><mtr><mtd><mrow><mo>∠</mo><mi>B</mi><mo>=</mo><mo>∠</mo><mi>E</mi></mrow></mtd></mtr><mtr><mtd><mrow><mi>B</mi><mi>C</mi><mo>=</mo><mi>E</mi><mi>F</mi></mrow></mtd></mtr></mtable></mrow></math>
  <p>∴ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>△</mo><mi>A</mi><mi>B</mi><mi>C</mi><mo>≌</mo><mo>△</mo><mi>D</mi><mi>E</mi><mi>F</mi></mrow></math>（SAS）.</p>
  <p>∴ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi><mi>C</mi><mo>=</mo><mi>D</mi><mi>F</mi></mrow></math>.</p>
</div>
```

### 尺规或网格作图

示例在线段两端用相同半径画弧，连接上下两交点，作出线段的垂直平分线。辅助痕迹保留在随答案交付的图中。

```html
<div class="answer-solution">
  <p>作法：分别以 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi></mrow></math>、<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>B</mi></mrow></math> 为圆心，以大于 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mfrac><mrow><mn>1</mn></mrow><mrow><mn>2</mn></mrow></mfrac><mi>A</mi><mi>B</mi></mrow></math> 的同一长度为半径画弧，设两组弧在直线上下的交点为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>P</mi></mrow></math>、<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>Q</mi></mrow></math>.</p>
  <p>连接 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>P</mi><mi>Q</mi></mrow></math>，直线 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>P</mi><mi>Q</mi></mrow></math> 即为所求.</p>
  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 140 110" width="140" height="110"><path d="M40 55 H100 M70 4 V106" fill="none" stroke="black"/><path d="M62 18 A44 44 0 0 1 78 33 M62 92 A44 44 0 0 0 78 77 M78 18 A44 44 0 0 0 62 33 M78 92 A44 44 0 0 1 62 77" fill="none" stroke="black"/><circle cx="40" cy="55" r="2"/><circle cx="100" cy="55" r="2"/></svg>
</div>
```

### 实际应用

长方形长比宽多 2 m，面积为 24 m²。写清单位、舍根原因与作答。

```html
<div class="answer-solution">
  <p>解：设宽为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi></mrow></math> 米，则长为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>2</mn><mo>)</mo></mrow></math> 米.</p>
  <p>由面积得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>(</mo><mi>x</mi><mo>+</mo><mn>2</mn><mo>)</mo><mo>=</mo><mn>24</mn></mrow></math>，整理得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>(</mo><mi>x</mi><mo>−</mo><mn>4</mn><mo>)</mo><mo>(</mo><mi>x</mi><mo>+</mo><mn>6</mn><mo>)</mo><mo>=</mo><mn>0</mn></mrow></math>.</p>
  <p>解得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><msub><mi>x</mi><mn>1</mn></msub><mo>=</mo><mn>4</mn></mrow></math>，<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><msub><mi>x</mi><mn>2</mn></msub><mo>=</mo><mo>−</mo><mn>6</mn></mrow></math>.</p>
  <p>检验：宽须为正，舍去 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>−</mo><mn>6</mn></mrow></math>. 当宽为 4 米时，长为 6 米，面积为 24 平方米，符合题意.</p>
  <p>答：这个长方形的宽为 4 米，长为 6 米.</p>
</div>
```

### 函数、统计与概率

直线过 (0,1)、(2,5)，用待定系数法求解析式。统计题写清样本与指标；概率题用列表或树状图列举等可能结果，写出有利数与总数之比。

```html
<div class="answer-solution">
  <p>解：设直线的解析式为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>y</mi><mo>=</mo><mi>k</mi><mi>x</mi><mo>+</mo><mi>b</mi></mrow></math>. 代入所给两点，得</p>
  <math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mrow><mo stretchy="true" fence="true" form="prefix">{</mo><mtable columnalign="left"><mtr><mtd><mrow><mi>b</mi><mo>=</mo><mn>1</mn></mrow></mtd></mtr><mtr><mtd><mrow><mn>2</mn><mi>k</mi><mo>+</mo><mi>b</mi><mo>=</mo><mn>5</mn></mrow></mtd></mtr></mtable></mrow></math>
  <p>解得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>k</mi><mo>=</mo><mn>2</mn></mrow></math>，<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>b</mi><mo>=</mo><mn>1</mn></mrow></math>. 故解析式为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>y</mi><mo>=</mo><mn>2</mn><mi>x</mi><mo>+</mo><mn>1</mn></mrow></math>（<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi></mrow></math> 为任意实数）.</p>
</div>
```
