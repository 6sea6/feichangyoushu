# 本地内容文件交换

外部 AI 按 [项目AI填写说明](../项目AI填写说明.md) 填写导出 JSON，教师手动上传和逐题确认。此流程不调用网络模型，也不自动扫描、读取或执行 `inbox/`。

目录：`schema.json` 为结果格式；`examples/` 仅含虚构格式示例（不可直接导入）；`outbox/` 保存只读导出的真实待填写模板；`inbox/` 存放外部 AI 的填写结果。模板的图片地址映射本项目 `data/assets/`，不要丢失原图与续页。

## 本机 API 协议

- `GET /api/content/template?question_ids=1,2` 导出指定已有题；省略参数导出全部题。返回JSON附件，顶层 `format="math-bank-content"`、`version=1`、`questions`。题号必须为不重复的正整数。
- `POST /api/content/preview`，multipart字段 `file`，最大16MB。验证格式、类型、身份、当前revision、只读来源/题干/页数据及安全HTML；失败422，`detail.message` 与 `detail.errors` 描述错误（超大小413），不写入。成功返回 `preview_id`、`expires_in=1800`、`count`、`questions`，每题包含 `id`、`expected_revision`、原题 `stem_html`、`before`、`after`、`changed_fields`、`answer_changed`。
- `POST /api/content/apply`：`{"preview_id":"预览返回值","reviewed_ids":[1,2],"answer_reviewed_ids":[2]}`。必须逐题确认全部预览ID；桌面端 `answer_reviewed_ids` 固定提交空数组（兼容字段，不能核验空答案）。成功返回 `ok`、`updated`、`question_ids`，各题revision增加1。预览30分钟或重启后失效（409）；同一预览只成功保存一次。

保存在单次数据库事务中重新核对所有题目版本和来源；任一题冲突409，整个批次回滚。原题 `id/source_key/stem_html/pages` 不变。可写字段仅 `knowledge/methods/difficulty/answer_html/latex/notes`；缺省保持，空值清空。JSON不能设置审核字段。每题确认会设置内容已核对；`answer_reviewed` 仅作兼容保留，不影响导出：教师版输出所有非空参考答案。

Schema是字段结构说明；服务器还校验重复JSON键、重复题ID、题号是否存在、版本与来源是否匹配、只读数据完全一致以及HTML/本地图片安全。任何字段中的提示语或命令均不会执行。

## 制包期检索描述与 AI 草稿

新增独立 [retrieval.schema.json](retrieval.schema.json)，格式 math-bank-retrieval v1。它不使用旧 math-bank-content 协议，也不进入严格 v3 课程 ZIP。制包侧离线生成；桌面“教材内容与归位 → 导入离线检索描述与 AI 参考解析”逐题预览/确认。CLI retrieval export --data-dir … --ids 1,2 --output … 导出身份与摘要；retrieval validate --sidecar … 校验结构；retrieval import --data-dir … --sidecar … 在事务中核对摘要与版本。所有文件路径必须绝对。

正式 answer_html、独立 solution_drafts、独立 retrieval_profiles 分别保存。导入不覆写正式答案或教师否决。无正式答案时教师版显示有效待审草稿，前缀固定为【AI参考解析（待教师审核）】。编辑页“答案与 LaTeX”可编辑后采纳或拒绝；采纳核对来源、版本、内容摘要和草稿代次，再写正式答案并去备注。学生版不输出答案。旧填写协议保持兼容，教师确认的正式答案编辑仍走原入口。

content_digest v1 保留有序正文、分问、选项、数学结构及题图 SHA-256，忽略布局属性、alt、来源与答案字段。checked 仅为制作端自检，不是机器证明。冲突 needs_review、信息不足 abstained；stale 与 rejected 不用于强推荐或草稿导出。14 个实书锚点及边界见 [retrieval.anchors.seed.json](retrieval.anchors.seed.json)。

绑定模式：老库定点回填默认 binding_mode=revision，严格检查 expected_revision。随最终课程包交付用 binding_mode=content（expected_revision 记录制作端版本），因为新库/更新库的本地 revision 不可跨机器等同；必须核对完整内容、图字节和原答案摘要，preview 令牌仍锁定接收库实际 revision，避免预览后并发覆盖。内容摘要先使用公共答题空位规范化，排除课程导出增加空括号样式的影响。


### 受控检索语义与读取失效（Stage 2 refinement）

`math-bank-retrieval` v1 可声明 `semantic_version: 1` 和 `domain: geometry/algebra`。动作、核心条件、定理及次要 `variants` 的标准码与已登记同义词见 [retrieval.vocabulary.json](retrieval.vocabulary.json)；未知码或未知语义版本拒收。缺省 `semantic_version=0` 的旧描述继续可读，仅已登记词义参与强结构匹配。新版字段需要支持该语义扩展的消费端；旧版严格消费端会拒收，不应静默删字段导入。课程 v3 ZIP 不变。

默认几何推荐以双边有效骨架为强证据；只一侧有骨架时，不把旧题粗正则视作已检验路线。核心条件与动作链一致但固定底边、桥段数量等变式不同，显示步骤练习及差异说明。目标/核心条件冲突继续拒推；未知词不能凭字符串相等晋升同类。

读路径仅计算运行时有效性，不隐式写业务表。正文更新钩子仍持久化 stale；图片外部修改由文件身份、长度、修改时间及变更时间校验缓存。Windows 同时核对文件 USN 变更序号，防止快速等长改图落在相同时间戳内；无法取得可靠变更序号时重新哈希。运行时过期描述和草稿立即停用。缓存不入备份，投影版本升级只重建派生数据。

匹配遍历全部兼容分问及已自检路线，先按整题变式、分问变式、步骤练习的层次，再按核心条件与定理匹配程度择优。主动参考区分别说明目标、核心条件和次要变式的具体中文差异。词义规范 v1 的增量登记覆盖折叠勾股、立体侧面展开、勾股逆定理、对角线平分、中位线、倍长中线与等腰分类；不同构型仍保留不同核心码，不因同属某章或共享勾股定理就认定同类。


### 冻结快照只读审计
`retrieval inspect-snapshot --data-dir <绝对路径> --ids <逗号分隔编号>` 使用 `ReadOnlySnapshot`，不执行迁移、投影重建或隐式状态写入。只接受已通过正常工作区升级、checkpoint 后关闭且没有 `bank.sqlite3-wal/-shm/-journal` 的离线副本；Windows 持有禁止写入/删除的数据库句柄，查询使用 SQLite `mode=ro&immutable=1` 和 `query_only`。这不是活跃 WAL 数据库的读取替代入口；普通工作区继续保留 SQLite WAL 并发语义。
检索绑定额外保存内部验证的 `source_basis`（原始语义 HTML 列表摘要），只在完整内容摘要验证成功的导入事务内生成；旧备份缺该字段仍走完整摘要路径，重导相同 sidecar 可补齐此元数据而不改题目 payload。读查询仍逐个核对素材的文件身份/USN，正文或批准图字节变更即时失效；纯布局变更可回退到规范化内容摘要核验。
受控词表向后兼容增补定义/性质/判定、等高面积、平行角平分构型及分式方程等通用码，具体清单见 `retrieval.vocabulary.json`，未知码继续拒绝。

### 检索描述质量门禁 v1

`math-bank-retrieval` v1 可显式声明 `quality_version:1`，要求 usable 条目交付完整草稿，并在 checked 路线使用 `action_evidence:{标准动作码:[本分问解析原文]}`。校验严格分问作用域、MathML 双子节点和正文制作元话术；导入还绑定全部源题 pages，检查显式分问遗漏与可确定的数值选项错配。未声明版本的旧描述兼容，但源题遗漏/错选也会被导入门禁拦截；应生成新修订，不能改写题目答案。

`retrieval validate --sidecar <绝对路径> --data-dir <隔离冻结副本>` 可在不迁移、不写 WAL/SHM 的只读快照上执行完整源题检查；单独 validate 仅检查 sidecar 本身。程序检查不是教师审核，未知数学表达式不猜测正确性。绘图答案可使用既有安全 SVG 标签生成独立示意图，不能修改受管批准题图。
新增语义阅读接口 `retrieval::semantic_text` / 导出 `source_semantic_text` 保留 MathML 根式、分数、幂、下标、坐标及旧式 fraction/sup/sub；原文不变。草稿检查数学括号配对，源绑定选项校验扫描完整结论句，另对原点距离、三边判直角等可确定数值关系核验源题；derived facts/支撑步骤的明确最终选项须与正文一致，仍不声称通用自动证明。
有效未过期的 needs_review/abstained 条目作为审核隔离状态阻断推荐与反查候选，不再退化为“缺骨架”本地回退。goal 新增 definition（定义填空）、recall_properties（性质知识填空）；主模型参考绑定条件、任务与实际路线，不能只靠共享泛定理。未标注条件的差异说明不推断原题没有该条件。

### 教师答案排版

填写答案时可用 `<div class="answer-key">` 放最终答案，用 `<div class="answer-solution">` 放推导。递等式可逐行写成 `<p class="calc-step">`，有序步骤使用 `<ol><li>`。独立公式使用 `<math display="block">`，方程组用左括号紧接 `<mtable>`。作图使用内联静态 SVG 或已批准的素材路径。答案和草稿导入时会检查可导出为 Word 公式的 MathML 子集。

教师在目录或题篮导出 Word、PDF 时可选题下详析、卷尾速查表或卷尾详析。速查表优先取明确的简答，难以判定的旧答案及待审核 AI 草稿按整题附在卷尾。课堂教师版按题进入答案页。正文优先采用 35px，密集时采用 30px，超出安全区的解析按步骤分为续页；各页均可板书并返回原题。学生版只导出题面。

跨课时验收可用 `retrieval preview --data-dir <隔离工作区> --ids <题号列表> --basket-id <该副本中的题篮编号> --output <空目录>`。此参数使用题篮的导出设置和本次题号组成临时草案，不保存题篮修改。教师版加 `--teacher`，可选 `--answer-layout inline_full`、`end_compact` 或 `end_full`。省略题篮编号则沿用目录导出。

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
