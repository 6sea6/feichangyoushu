# 初中数学答案格式标准与全链路改进研究报告

> **调研范围与一手证据**：本报告基于严格只读核查，一手素材涵盖：① **2024–2027 新课标人教版初中数学全六册实书教材**（七上 201 页、七下 200 页、八上 182 页、八下 204 页、九上 186 页、九下 133 页）关键例题页的逐页视觉核验；② **冻结开发库 `originals/` 全部 114 份原稿 PDF** 扫描及其中 2 份自带完整参考答案/解析的原件（`八上期中试卷.pdf`、`初二数学第一学期第11周周末作业.pdf`）逐页视觉核验；③ **开发库 49 条正式 `answer_html`（ID 1588–1636）+ 21 条库内 `solution_drafts` + `stage2-v2-292-sidecar.json` 290 份 AI 解析草稿**全量脚本统计与抽样复核；④ **校验、存储、导出、渲染、前端与制包文档全链路源码审计**。

---

## 一、实书教材与自带答案试卷的真实规范画像

### 1.1 人教版新课标六册实书教材核查总览

经逐册核验封面、目录与书末全部页码，**全套六册（2022 课标新版）书后均不附带“复习题参考答案”或“部分中英文词汇索引”**：
- 七上（201 页，偏移 `PDF = 印刷页 + 7`）：P192 综合与实践后直接为后记（PDF p200）、封底（p201）。
- 七下（200 页，`PDF = 印刷页 + 7`，自带完整文字层）：P192 后为综合与实践（PDF p195–199）、后记（p200）。
- 八上（182 页，`PDF = 印刷页 + 7`）：P173 复习题 18（PDF p180）后为后记（p181）、封底（p182）。
- 八下（204 页，`PDF = 印刷页 + 6`）：P196 综合与实践（PDF p202）后为后记（p203）、封底（p204）。
- 九上（186 页，`PDF = 印刷页 + 7`）：P176 综合与实践（PDF p183）后为后记（p184）、封底（p186）。
- 九下（133 页，`PDF = 印刷页 + 5`）：至 P128 复习题 34（PDF p133）结束，无书后答案页。

因此，**人教版教材对初中数学作答书写与排版的权威标准，全部体现在六册正文的例题解答范式中**。经逐册渲染核看，六册体例高度一致，核心规则如下：

| 维度 | 人教版实书教材统一规范 | 一手实书证据（印刷页 / PDF页） |
|---|---|---|
| **句末标点** | 全部数学正文与例题解答句末统一使用**实心句点 `．` / `.`**（绝不使用空心 `。`）；多小问中前问末尾用全角分号 `；`，末问用实心点 `.` | 七上 P53 例3（p60）、七下 P14 例1（p21）、八上 P33 例1（p40）、八下 P15 例4（p21）、九上 P20 例1（p27）、九下 P110 例1（p115） |
| **小问与方程编号** | 小问一律**全角括号 `（1）` `（2）`**；方程/不等式标号用圆圈数字 **`①` `②` `③`**，置于独立方程右侧对齐 | 七上 P53 例3/例4（p60）、七下 P92–93 例1–例3（p99–100）、P139 例1（p146） |
| **开头引导词** | 计算/求解/应用/函数/统计用 **`解：`**；几何与命题推理用 **`证明：`**；尺规作图用 **`作法：`**；分式方程验根用 **`检验：`**；应用题收尾用 **`答：`** 或 **`因此，……`**（教材中 `分析：` 与正式解答分离） | 七上 P133 例1（p140，`分析：`→`解：`→`答：`）、七下 P23 例（p30，`证明：`）、八上 P37/P40/P49（p44/p47/p56，`作法：`）、八上 P165–166 例1–2（p172–173，`检验：`） |
| **`∵`/`∴` 逻辑阶梯** | 自七下 P14 例1 旁注正式引入“此处符号‘∵’表示‘因为’，符号‘∴’表示‘所以’”起，**每步推理独占一行，左端对齐**；补充并列条件用 **`又`** 领起，同类省略用 **`同理`** | 七下 P14 例1（p21）、P23 例（p30）、八上 P33 例1（p40）、八下 P57 例1/P60 例4/P69 例1/P77 例6（p63/p66/p75/p83）、九上 P151 例2（p158）、九下 P11/P14/P20/P52–53（p16/p19/p25/p57–58） |
| **推理依据括号** | 依据用**全角中文括号 `（...）`**，置于该行末尾**逗号/句点之前**；如 `∴ ∠1=∠2（两直线平行，同位角相等）.`、`∴ △ABC≌△ABD（SAS）.`；判定缩写 `SSS/SAS/ASA/AAS/HL` 用**正体大写** | 七下 P14 例1（p21）、P23 例（p30）、八上 P33 例1（p40） |
| **左侧单大括号 `{`** | 用于四大场景：① 二元一次方程组及最终解；② 一元一次不等式组；③ 全等三角形三条件组（`在△ABC和△ABD中，{ AC=AD, ∠CAB=∠DAB, AB=AB,`）；④ 分段函数解析式。**全部左大括号闭合右侧留空、内部各行左对齐、行尾带逗号（末行可带句点或逗号）** | 七下 P92–93 例1–3（p99–100）、P97 例7（p104）、P139 例1（p146）；八上 P33 例1（p40）；八下 P123（p129）、P132 探究1（p138） |
| **多步递等式对齐** | 混合运算、因式分解、整式/根式计算**逐行换行，所有 `=` 纵向对齐**；首行写 `原式=...` 或抄原式，每步化简占一行 | 七上 P53–54 例3（p60–61）、P174 例2（p181）、八上 P129 例（p136）、八下 P15 例4–5（p21） |
| **独立方程/公式居中** | 解方程（去分母/去括号/移项/合并同类项/系数化为1）、配方法/求根公式、均值/方差计算、概率 `P(A)=...` 中，关键方程与结果**独立成行居中展示** | 七上 P128 例7（p135）、八上 P165–166（p172–173）、八下 P170 例1（p176）、九上 P8/P12（p15/p19）、九下 P113 例2（p118） |
| **专用数学符号** | 全等用国产平横 **`≌`**（非西文 `≅`）；相似用 **`∽`**；垂直用 **`⊥`**；平行用 **`//` / `∥`**；度分秒用 **`°` `′`**；直角三角形用正体 **`Rt△`**；圆用 **`⊙O`**；二次方程根用下标 **`x₁, x₂`** 并注明 **`（不符合题意，舍去）`** | 八上 P33（p40）、八下 P26（p32）、P73（p79）、九上 P20 例1/P151 例2（p27/p158）、九下 P11（p16） |
| **图文表配位** | 尺规作图（必画弧痕）、不等式组（必配数轴）、一次函数（必配“列表表 + 坐标系图”）、概率枚举（必配二维列表表或树状图）、辅助线证明（必配含虚线辅助线的图），**图/表紧跟对应步骤或右置旁排**，与文字引用编号一一对应 | 七下 P139 图11.3-2（p146）、八上 P37 图14.2-13/P40 图14.2-18/P49 图14.3-3（p44/p47/p56）、八下 P120 表23.2-4/图23.2-4（p126）、九上 P151 图30.1-10（p158）、九下 P110 表34.2-2/P112 图34.2-2（p115/p117） |

### 1.2 冻结库 114 份原稿 PDF 中两类真实答案样张对照

全量扫描 `D:\Lab\1\dev-runtime\test-data\workspace\originals\*.pdf.gz`（共 114 份，全部具备完整文字层），确认**仅 2 份原稿自带答案页**（同时已专门核验第 10 周 `be3a253f` 共 4 页、第 14 周 `c013afcf` 共 4 页，均无答案页）。这两份原稿恰好代表国内教研中最典型的**两种真实答案体例**：

1. **正规考试“参考答案与评分标准”体例——`八上期中试卷.pdf`（`69c1c943...`，PDF p7–12 / 答案第 1–6 页）**：
   - **卷尾集中独立成篇**：页眉页脚独立编号（`参考答案与评分标准 第1页（共6页）`），开头给评分总说明。
   - **选择题（p7）**：10 题浓缩为一张 `2行 × 11列` 紧凑横向表格（题号 1–10 / 选项 C A A C B D D B D C），仅占约 2 cm 高度。
   - **填空题（p7）**：6 题排为 3 列 2 行紧凑简答网格（如 `11. 4ab(a−2b)`、`16. (1) x^n−1; (2) 1`），仅占 2 行。
   - **解答题（p7–12，第 17–25 题）**：
     - 每题标满分：`17.（本小题满分 10 分）`；
     - 递等式计算（Q17，p7）：每步一行 `=` 纵向对齐，右侧用点引导线 `······· 2 分` 标明累计评分点；
     - 全等证明（Q18 p7–8、Q22 p9、Q24 p10–11）：**严格复用人教版三行左大括号 `{` + 逐行 `∵`/`∴` + 全角 `（SSS）`/`（SAS）`/`（AAS）` + 一题多解（`或者：...`）**；
     - 作图与辅助线配图（Q19 p8 网格对称 2 图、Q20 p8 尺规作图 1 图含明显圆规弧痕、Q24 p10 补全图形与倍长中线虚线 2 图、Q25 p11–12 造桥选址网格 3 图）：**9 道解答题中有 4 题（44%）共配 8 幅解答图**，明确写“如图所示，△A′B′C′即为所求”“如图，延长 BF 至点 G，使得 FG=BF，连接 CG.”。
2. **网题/作业“解析详解”体例——`初二数学第一学期第11周周末作业.pdf`（`05028588...`，PDF p5–15）**：
   - **三层结构显式分离**：每题按 **`【答案】`**（客观题仅放字母或结果，解答题放标准步骤+作图）、**`【解析】`**（思路点拨与考点说明）、**`【详解】`**（客观题完整推导，末句统一收口 `故选：C.` / `故答案为：29.`）组织；
   - **解答题仍守人教版格式**：Q16（p10）、Q23（p14）、Q24（p14–15）全部采用逐行 `∵`/`∴` 与三行左大括号 `{`，Q22（p13）配 2 幅坐标网格作图；
   - **可借鉴与应摒弃之处**：其“**答案与详解分离**”便于快速批改与讲评，值得吸收；但其自身存在大量网题模板废话（`本题考查了……熟练掌握……是解题的关键`）、字形失范（如 p5 Q2 `AAS/SAS` 误用斜体、p10 Q16 `≅` 与 `△` 偏小、p12 Q20 出现 `【解析】1. 略 2. 略 3. 略`、p15 Q24 笔误 `DE=EF=EF`），**不应照搬，必须以人教版教材与正规期中期末评分标准为准绳**。

---

## 二、目前项目答案格式的根因诊断清单（按 P0 / P1 / P2 分级）

### 2.0 现状数据全景对比（49 条库内原稿答案 vs 290 份 AI 草稿 vs 教材/试卷规范）

对冻结开发库 `bank.sqlite3` 全部 49 条非空 `answer_html`（ID 1588–1636，对应 `八上期中试卷` 25 题与 `第11周周末作业` 24 题）、21 条库内 `solution_drafts`（`g8-term1-week14`）及 `D:\Lab\1\qa\stage2-v2-292-sidecar.json` 全部 290 份 `solution_draft.html`（共 292 条，2 条 `needs_review` 无草稿）做全量统计：

| 诊断指标 | 人教版教材 / 正规试卷标准 | 开发库 49 条 `answer_html` | Sidecar 290 份 AI 草稿 | 差距结论 |
|---|---|---|---|---|
| **使用 `∵`/`∴` 逻辑阶梯** | 几何证明近 100% 逐行使用 | **0 / 49 (0.0%)** | **0 / 290 (0.0%)** | 全军覆没，全部退化为口语“因为…所以…/故…” |
| **使用左大括号 `{` / `<mtable>`** | 全等/方程组/不等式组/分段函数标配 | **0 / 49 (0.0%)** | **0 / 290 (0.0%)** | 全军覆没，连期中卷原稿 4 处大括号均被压平 |
| **单 `<p>` 文字墙比例** | 解答题逐行分段，绝无长段墙 | 16 / 49（均为简短客观测答） | **187 / 290 (64.5%)**（选 78.8%、填 83.7%、解 26.7%；≥120 字单段墙 30 份，最长 214 字） | 严重可读性硬伤，多步证明揉成一整段 |
| **客观题简答与详析分离** | 选择表/填空简答在前，详解独立 | 混乱：期中卷仅 `答案：C.`；11周卷混写 `答案：C.`+长解析 | 极乱：选择 104 题仅 16 题以 `答案：` 开头，85 题以 `解：` 开头把字母藏在段尾，25 题连 `故选` 都没有；填空 98 题仅 6 题标 `答案：` | 教师无法扫视对答案，也无法生成答案速查表 |
| **解答插图保留率** | 期中卷解答题 44% 含解答图（8图） | **0 / 49 (0.0%)**（原稿 8+2 图全丢） | 9 / 290 (3.1%) 含内联 `<svg>`（共 15 幅） | **所有内联 `<svg>` 在 Word/PDF 被静默丢弃、在课堂 HTML 被脱光成白框！** |
| **独立块级公式 (`display="block"`)** | 方程组/大括号/关键结果居中独行 | **0 / 49 (0.0%)** | **0 / 290 (0.0%)** | 且 `adapter.rs` 根本不识别 `display="block"` |
| **开头引导词一致性** | 解答题统一 `解：` / `证明：` / `作法：` | 31 条以 `答案：` 开头（与导出器 `参考答案` 标题重复）；16 条直接 `(1)` 开头缺 `解：` | 203 条 `解：`、18 条 `证明：`、22 条 `答案：`、45 条直接 `（1）` 开头；`解：（1）`（11）与 `（1）解：`（19）混用 | 体例割裂，导出后频繁出现标题叠加 |
| **符号与标点编码一致性** | 统一 `≌`/`⊥`/`°`/`−`/`.`/`（1）` | 垂直全用 `⟂`（U+27C2，6条）；度数全用 `<sup>∘</sup>`（U+2218，12条）；分问全半角 `(1)`（16条） | 垂直混用 `⊥`(34) 与 `⟂`(20)；度数混用 `°`(63) 与 `∘`(43)；减号混用 `−`(93) 与 `-`(48，104个`<mo>-`)；分问混用 `（1）`(59) 与 `(1)`(6)；句末 93.4% 用 `。` | 同库同批次内编码五花八门 |
| **MathML 语义正确性** | 单字母 `<mi>` 斜体、算符用 `<mo>` | 11 条用 `<mi>△</mi>` 导致三角形符号在 OMML 倾斜 | 22 份 (7.6%) 在 `<math>` 外裸写 `AB=AC`；91 份 (31.4%) 出现多字母 `<mi>AB</mi>`（浏览/课堂变正体，Word 变斜体）；30 处 `<mi>△</mi>` / `<mi>±</mi>` 误标算符 | 跨端字形不一致（屏幕正体 vs Word 斜体） |

---

### 2.1 P0 级根因问题（阻塞性功能/数据丢失与规范死锁）

#### [P0-1] 渲染层：内联 `<svg>` 答案配图在 Word/PDF 静默消失、在课堂 HTML 退化为空白框
- **涉及层面**：Word/PDF/课堂渲染层
- **精确代码证据**：
  1. 协议明确鼓励绘图答案使用安全 `<svg>`（[content/README.md](file:///D:/Lab/1/content/README.md#L48)），白名单 `SAFE_TAGS`（[question_edit.rs](file:///D:/Lab/1/crates/core/src/question_edit.rs#L17)）和 `stage2-v2-292-sidecar.json` 中已有 9 题共 15 幅精心生成的路径轮廓化 `<svg>`（如 `new-bank-20261116:pdf-41:solution:q22`）。
  2. **Word/PDF 导出完全未实现 `<svg>` 分支**：[adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs#L356-L605) 的 `visit()` 只处理 `img`（L457）、`math`（L436）、`table`（L519）等标签，对 `node.tag == "svg"` 无任何处理，直接跌落到 L599–603 递归子节点——所有 `<path>`/`<line>`/`<circle>` 被静默丢弃（零报错、零图像），若 SVG 含 `<text>` 还会把坐标文字漏成正文乱码！
  3. **课堂 HTML 剥光全部 SVG 绘图属性**：[classroom/engine.rs](file:///D:/Lab/1/crates/render/src/classroom/engine.rs#L308-L350) 的 `Builder::safe()` 属性白名单仅放行 `class/width/height/...`，**直接过滤掉了 `viewBox`、`d`、`x1/y1/x2/y2`、`cx/cy/r`、`points`、`fill`、`stroke`、`stroke-width`**！导致课堂 HTML 导出后保留一个 420×280 的空 `<svg>` 白框，图形全无。
  4. 与此同时，项目在 [svg.rs](file:///D:/Lab/1/crates/render/src/svg.rs#L112-L130) 中本来就具备成熟的 `svg_to_print_png` 和 `svg_to_vector` 能力，只是仅用于 `/assets/*.svg` 图片，从未接入内联 `<svg>`！

#### [P0-2] 门禁层：`quality.rs::balanced_math` 将人教版标准左侧单大括号 `{` 判为语法错误，直接锁死全库证明与方程组格式
- **涉及层面**：校验与门禁层
- **精确代码证据**：
  - [quality.rs](file:///D:/Lab/1/crates/core/src/retrieval/quality.rs#L70-L81)：
    ```rust
    fn balanced_math(s:&str)->Result<(),CoreError>{
        let mut stack=vec![];
        for c in s.chars(){match c {
            '('|'（'|'['|'［'|'{' =>stack.push(c),
            ')'|'）'|']'|'］'|'}' =>{ ... }
        }}
        if !stack.is_empty(){return Err(invalid("解析数学括号未闭合"));}Ok(())
    }
    ```
  - **致命矛盾**：本项目自己的 LaTeX 转换器（[latex/converter.rs](file:///D:/Lab/1/crates/render/src/latex/converter.rs#L278-L286)）把 `\begin{cases}...\end{cases}` 转为 `<mrow><mo stretchy="true" fence="true" form="prefix">{</mo><mtable>...</mtable></mrow>`，且 OMML 渲染器（[math.rs](file:///D:/Lab/1/crates/render/src/math.rs#L891-L900)）专门支持这种单侧左大括号生成原生 Word 可伸缩 `<m:d>`！然而 `quality::draft()` 调用 `balanced_math(&render(&tree, false))` 时，遇到单侧 `'{'` 入栈后永远等不到 `'}'`，直接报错 `解析数学括号未闭合`！
  - **直接后果**：290 份 AI 草稿中 `{` 和 `<mtable>` 使用率均为 **0.0%**，制作者被迫把全等三角形三行大括号、方程组、不等式组、分段函数全部压平为逗号串接的一行散文，严重背离人教版教材与评分标准。

#### [P0-3] 数据模型与协议层：简明答案（Key）、分步详析（Solution）、评分点（Rubric）混为单一 `answer_html` 字段
- **涉及层面**：数据模型与协议层
- **精确代码证据**：
  - 数据库 `questions.payload`（[content_exchange.rs](file:///D:/Lab/1/crates/core/src/content_exchange.rs#L23-L30)、[question_edit.rs](file:///D:/Lab/1/crates/core/src/question_edit.rs#L631-L650)）与检索草稿 `solution_drafts`（[retrieval.rs](file:///D:/Lab/1/crates/core/src/retrieval.rs#L144)）均只有**唯一一个富文本字段 `answer_html` / `solution_draft.html`**，没有结构化的简明答案（如选择字母 `C`、填空最终值 `29`）、完整解析过程与可选评分点分层。
  - **直接后果**：
    1. 同一题库内答案形态分裂：`八上期中试卷` Q1–10 存 `<p>答案：C.</p>`（无解析），`第11周周末作业` Q1–10 存 `<p>答案：C.</p><p>详细推导…</p>`，而 Sidecar 290 份草稿中 81.7% 的选择题、90.8% 的填空题直接以 `<p>解：…</p>` 开头，把最终答案埋在段落末尾。
    2. 教师版导出（[export_input.rs](file:///D:/Lab/1/crates/core/src/export_input.rs#L41-L50)、[html.rs](file:///D:/Lab/1/crates/render/src/html.rs#L173-L178)、[docx.rs](file:///D:/Lab/1/crates/render/src/docx.rs#L144-L150)）只有 `teacher: bool` 二元开关，**只能千篇一律在每道题下方塞进整块 `参考答案`**，既无法像正规试卷（`八上期中试卷.pdf` p7）那样在卷尾生成“选择题速查表 + 填空题简答栏 + 解答题分步标准答案”，也无法提供“仅打印简明答案”或“选择题括号内直接标红答案”模式。
    3. 客观题强制逐题跟排答案，导致原本 4 页的 25 题期中卷导出教师版后膨胀至 10+ 页，且每道 1 个字母的选择题都要额外占用 2–3 行。

#### [P0-4] 课堂大屏渲染层：答案幻灯片固定 `1600×900` 且 `overflow:hidden`，长解析底部直接被裁切丢失
- **涉及层面**：课堂 HTML 渲染层
- **精确代码证据**：
  - [classroom/engine.rs](file:///D:/Lab/1/crates/render/src/classroom/engine.rs#L799-L806) 直接将整段 `question.answer_html` 塞入单张 `<section class="slide question">` 的 `<div class="qtext">`。
  - [classroom/style.html](file:///D:/Lab/1/crates/render/resources/classroom/style.html#L5) 强制 `.slide { width:1600px; height:900px; overflow:hidden; }`，[style.html](file:///D:/Lab/1/crates/render/resources/classroom/style.html#L11) 强制 `.qtext { top:108px; font-size:35px; line-height:1.65; }`，且 [runtime.js](file:///D:/Lab/1/crates/render/resources/classroom/runtime.js) 对答案页**无滚动、无自动缩字、无自动分页、无与原题同屏对照/一键显隐开关**。
  - **实测容量核算**：扣除顶部标题（108px）与底部返回按钮/工具栏（123px），可用高度仅 `669px`；在 `35px × 1.65 = 57.75px` 行高及 `18px` 段后距下，**单页最多容纳 9–10 行（约 300 字）**。而 `stage2-v2-292-sidecar.json` 中大量解答题达 350–566 字、15–25 行（如 `pdf-36:solution:q24` 566 字、`pdf-41:solution:q22` 482 字+280px高SVG、`DB ID 1611` 384 字 12 段），在教室大屏上**下半截证明与结论会被硬生生截断消失**，且老师根本无法看到原题题干与题图！

---

### 2.2 P1 级根因问题（严重排版硬伤、体例失范与门禁漏洞）

#### [P1-1] Word/PDF 渲染层：“参考答案”标题无视觉区分、与正文“答案：”双重/三重叠加，且计算题教师版残留空白答题行
- **涉及层面**：Word/PDF 渲染层
- **精确代码证据**：
  1. **双重/三重标题叠加**：[html.rs](file:///D:/Lab/1/crates/render/src/html.rs#L175) 和 [docx.rs](file:///D:/Lab/1/crates/render/src/docx.rs#L146) 无条件插入 `<p class="heading">参考答案</p>` / `QuestionHeading("参考答案")`。当题目是库内原稿答案（31/49 条以 `<p>答案：...` 开头）或待审 AI 草稿（[retrieval.rs](file:///D:/Lab/1/crates/core/src/retrieval.rs#L694) 注入 `<p>【AI参考解析（待教师审核）】</p>`，且 22/290 条自身以 `<p>答案：...` 开头）时，实际输出变成：
     `参考答案` → `【AI参考解析（待教师审核）】` → `答案：B.`（三重头衔堆叠！）。
  2. **答案区与题干视觉零区分**：[docx.rs](file:///D:/Lab/1/crates/render/src/docx.rs#L1174-L1225) 中 `QuestionHeading` 样式既**不加粗**（L1221 仅 `Title` 和 `PaperSection` 加粗），也无字体色差、无左缩进、无浅灰底纹或左竖线框；[html.rs](file:///D:/Lab/1/crates/render/src/html.rs#L44) 中 `.heading` 同样只有 `break-after:avoid`，无加粗、无样式。结果“参考答案”四个字混在 10.5pt 正文宋体中，肉眼极难与上一题题干/选项区分！
  3. **多小问计算题在教师版仍印空白作答行**：虽然 [flow_regions.rs](file:///D:/Lab/1/crates/render/src/flow_regions.rs#L994) 在 `teacher=true` 时跳过了题尾 `q.answer_lines`，但 [print_content/prepare.rs](file:///D:/Lab/1/crates/core/src/print_content/prepare.rs#L335-L341) 根本没有传入 `teacher` 参数，仍通过 `configure_calculations_in` 把 `<div class="calculation-space" data-answer-lines="3">` 写入题干表格单元，再由 [adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs#L442-L453) 和 L785–810 展开为物理 `Block::AnswerSpace` 行！教师版导出“计算：(1)… (2)…”时，题干下方会先空出 3–6 行大白框，再在下面印 `参考答案`。

#### [P1-2] Word/PDF 渲染层：`<ol>`/`<ul>`/`<li>` 编号丢失、`<math display="block">` 退化为行内、手写 `{` 缺 `fence="true"` 在 Word 中不伸缩
- **涉及层面**：Word/PDF 渲染层与 MathML 转换层
- **精确代码证据**：
  1. **列表编号被静默吞噬**：[项目AI填写说明.md](file:///D:/Lab/1/项目AI填写说明.md#L24) 明确推荐答案使用 `ol`、`li`，但 [adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs#L594-L598) 仅把 `ul`/`ol`/`li` 当作普通 `BLOCK_TAGS` 拆包递归，**完全丢失序号 `1. 2. 3.` 和项目符号**，导致尺规作图步骤若写成 `<ol><li>` 在 Word/PDF 中失去步号。
  2. **块级公式被强降为行内公式**：[adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs#L436-L441) 遇到 `<math>` 一律推送 `Inline::Formula`，**完全无视 `display="block"` 属性**，导致 [model.rs](file:///D:/Lab/1/crates/render/src/model.rs#L190) 已建好的 `Block::Formula`（以及 [docx.rs](file:///D:/Lab/1/crates/render/src/docx.rs#L358) 的 `m:oMathPara` 和 [html.rs](file:///D:/Lab/1/crates/render/src/html.rs#L227) 的 `.display-math`）成了死路径！方程组、大括号证明条件、独立结论式均无法按人教版规范居中/独立成块排版。
  3. **大括号 OMML 匹配条件过脆**：[math.rs](file:///D:/Lab/1/crates/render/src/math.rs#L891-L900) 要求 `<mrow>` 首元素必须同时满足 `tag=="mo"`、**显式 `fence="true"`**、`text=="{"` 且 **`node.children.len()==2`** 且末元素是 `mtable`。若手写或 AI 输出 `<mrow><mo>{</mo><mtable>...</mtable></mrow>`（漏写 `fence="true"`），或在 `<mrow>` 末尾带了逗号 `<mo>，</mo>`（len==3），Word OMML 会直接退化为普通 10.5pt 的小 `{` 字符，完全不能跨三行伸缩！

#### [P1-3] 内容与 AI 草稿体例层：零 `∵`/`∴`、零大括号、单段文字墙、跨端 MathML 字形分裂与标点混用
- **涉及层面**：内容与 AI 草稿体例层
- **精确数据与反例**：
  1. **推理体例全面退化为散文墙**：
     - 290 份草稿中 `∵`/`∴` 均为 **0 份**，`{`/`<mtable>` 均为 **0 份**；187 份（64.5%）被塞进唯一 `<p>` 中。
     - 典型反例：`new-bank-20261116:pdf-01:review:q15`（解答题，**214 字几何倍长中线全等证明全部堆在 1 个 `<p>` 里**）、`new-bank-20261116:pdf-36:solution:q24`（解答题，566 字仅拆 3 个 `<p>`，每段近 200 字）、`DB ID 1605`（把期中卷 Q18 原稿规范的三行 `{` 全等证明压平为 `在△ABD和△BAC中，AC=BD，BC=AD，AB=BA.`）。
  2. **MathML 标签语义失范导致跨端字形分裂**：
     - **多字母 `<mi>` 泛滥（91/290 份，31.4%）**：如 `<mi>PD</mi>`、`<mi>ABC</mi>`。按 MathML Core 标准，浏览器/Edge/课堂 HTML 会把 ≥2 字符的 `<mi>` 渲染为**正体**，而 [math.rs](file:///D:/Lab/1/crates/render/src/math.rs#L875) 将所有未标 `mathvariant` 的 `<mi>` 统一标成 `MathStyle::Italic`（斜体）——同一份答案在前端预览与课堂是正体 `AB`，在 Word/PDF 中却变成斜体 *AB*！
     - **几何/运算符号误用 `<mi>`（30 处+，含全部 11 条库内几何答案）**：如 `<mi>△</mi>`（`DB ID 1605/1636`、`pdf:0502858836fd:q2/q7/q8`）和 `<mi>±</mi>`（`w14-q10`、`pdf:0502858836fd:q9`）。因 [fonts.rs](file:///D:/Lab/1/crates/render/src/fonts.rs#L34-L36) 未将 `△` 列入 `upright_text_symbol`，Word OMML 中 `△` 被强制斜体化。
     - **裸文本公式与 MathML 混排（22/290 份，7.6%）**：如 `l09-act2-q5` 同句中裸写 `AB=AC，∠ABC=70°` 又穿插 `<math>`，导致同段字号、字体、间距跳变。
  3. **符号码点与标点混乱**：
     - 垂直符号在 290 份草稿中 `⊥`（U+22A5，34 份）与 `⟂`（U+27C2，20 份，也是 `latex/vendor/unimathsymbols.txt` 中 `\perp` 的映射输出）并存；
     - 度数符号 `°`（U+00B0，63 份）与 `<msup><mn>60</mn><mo>∘</mo></msup>`（U+2218，43 份）并存；
     - 负号/减号 `−`（U+2212，93 份）与 ASCII 连字符 `-`（48 份，共 104 个 `<mo>-</mo>`）混用；
     - 句末句号：93.4% 的 AI 草稿写 `。`，导出时 [adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs#L330) 和 [classroom/engine.rs](file:///D:/Lab/1/crates/render/src/classroom/engine.rs#L278) 才暴力全局 `.replace('。', ".")`，而前端桌面预览（[previewHtml.ts](file:///D:/Lab/1/frontend/src/previewHtml.ts)）不做替换，造成“屏幕看 `。`、打印变 `.`”的不一致；同时 `.replace('。', ".")` 还会把中文句末换成极窄的半角英文点 `.`，视觉紧贴汉字末尾。

#### [P1-4] 校验与门禁层：安全白名单与 OMML 渲染器脱节；`retrieval validate` 漏跑 MathML 导出兼容检查
- **涉及层面**：校验与门禁层
- **精确代码证据**：
  1. **白名单允许但导出必崩溃的“陷阱标签/属性”**：
     - [question_edit.rs](file:///D:/Lab/1/crates/core/src/question_edit.rs#L17-L18) 的 `SAFE_TAGS`/`SAFE_ATTRIBUTES` 放行了 `menclose`、`mphantom`、`mmultiscripts`、`none`、`mprescripts` 以及 `linethickness`、`mathsize`、`data-latex`、`notation`；
     - 但 [math.rs](file:///D:/Lab/1/crates/render/src/math.rs#L764-L772) 和 L1042 对上述标签和属性一律返回 `RenderError::Unsupported`，`mathvariant` 除 `normal`/`italic` 外（如 `bold`、`double-struck`）也直接报错！也就是说，通过 `validate_answer_html` 存入题库的答案，会在教师真正导出 Word/PDF 时突然炸毁整份试卷。
  2. **`retrieval validate` / `retrieval import` 漏检 OMML 兼容性**：
     - [retrieval.rs](file:///D:/Lab/1/crates/core/src/retrieval.rs#L410-L431) 的 `validate_draft()` 仅执行 `validate_answer_markup` + `quality::draft` + `sanitize_edit_html`，**并未调用 `math_bank_render::validate_formula_html`**（尽管 [数据包协议.md](file:///D:/Lab/1/数据包协议.md#L183) 明确要求在校验/导入阶段前置 OMML 兼容检查）。
  3. **规范文档本身自相矛盾**：
     - [项目AI填写说明.md](file:///D:/Lab/1/项目AI填写说明.md#L24-L30) 示例写 `{"answer_html": "<p>答案 $\\frac{1}{2}$。</p>"}`（用 `。`、推荐 `ol/li`、用 `答案 ` 无冒号）；
     - [retrieval.md](file:///D:/agent/skills/create-math-data-package/references/retrieval.md#L22) 写 `答案：… 解：（1）…（2）…；证明：∵… ∴…`（但同一份指南 L49 示例自己却写成 `<p>解：作点 A 关于直线的对称点 A′…</p>` 没用 `∵`/`∴`，且 L93 没提醒 `balanced_math` 禁用了 `{`）；
     - 导致不同批次 AI 产出的答案风格各行其是。

---

### 2.3 P2 级根因问题（交互效率与细节体验短板）

#### [P2-1] 前端目录页硬编码禁止教师版导出，且答案预览框高度定死
- **涉及层面**：前端展示与编辑层
- **精确代码证据**：
  1. [SourceCatalog.tsx](file:///D:/Lab/1/frontend/src/features/library/SourceCatalog.tsx#L142) 导出原资料目录时**硬编码 `teacher: false`**，界面上没有任何“学生版/教师版”切换按钮；教师必须把整套卷子先加入“组卷题篮”（[Baskets.tsx](file:///D:/Lab/1/frontend/src/features/basket/Baskets.tsx#L58)）才能导出教师版。
  2. [QuestionEditor.tsx](file:///D:/Lab/1/frontend/src/features/editor/QuestionEditor.tsx#L180) 与 L302、[RetrievalControls.tsx](file:///D:/Lab/1/frontend/src/features/retrieval/RetrievalControls.tsx#L26-L27) 及 L50、[ContentWorkspace.tsx](file:///D:/Lab/1/frontend/src/features/content/ContentWorkspace.tsx#L108) 中所有答案预览都使用定高 `<iframe>`（`height={170}` / `200` / `240`），而非题目预览已采用的 `autoHeight`（`ShadowAutoPreview`），查看多小问解答题或带图解答时必须反复在狭小内嵌框内滚动；且编辑页缺少常用数学结构快捷模板（如三行全等大括号、方程组、`∵`/`∴`、分式方程检验块）。
  3. [previewStyles.ts](file:///D:/Lab/1/frontend/src/previewStyles.ts#L13) 使用无衬线 `"Microsoft YaHei"` 预览答案，与印刷体宋体/Times New Roman/STIX 差异较大，且缺少 `answer-key` / `answer-solution` 的层次样式。

#### [P2-2] `quality.rs` 对公式与分问的局部脆弱性
- **涉及层面**：校验与门禁层
- **精确代码证据**：
  - [quality.rs](file:///D:/Lab/1/crates/core/src/retrieval/quality.rs#L179-L214) 的 `final_choice` 虽能匹配 `答案：B` 和 `故选B`，但未强制要求选择题给出结构化简明答案，也未检查解答题的最小结构质量（如单 `<p>` 超过 150 字预警、几何证明缺换行、分式方程解答缺“检验”、尺规作图缺结论句或配图标记）。
  - [content_exchange.rs](file:///D:/Lab/1/crates/core/src/content_exchange.rs#L282-L327) 的 `validate_answer_html` 只做 XSS 安全检查，**对人工/AI 经 `content/inbox` 提交的正式答案完全不做 MathML 节点数检查、括号配对检查或 OMML 导出兼容检查**。

---

## 三、统一可落地的初中数学答案格式标准提案

### 3.1 人教版初中数学统一书写与排版总则（全端共用）

1. **符号与编码唯一规范**（存储层即统一，消除跨端分裂）：
   - **推理符号**：几何与命题推理统一用 **`∵`**（U+2235）与 **`∴`**（U+2234），**每一步 `∵` / `∴` 独占一个 `<p>` 段落**，禁止把 3 步以上推理压进单段文字墙；补充条件用 `又 ∵` / `又`，同类步骤用 `同理，`。
   - **几何与关系符号**：全等统一用 **`≌`**（U+224C，渲染器兼容 `≅`）；相似 **`∽`**（U+223D）；垂直统一用 **`⊥`**（U+22A5，禁用 U+27C2 `⟂` 混用）；平行统一用 **`∥`**（U+2225）；角 **`∠`**（U+2220）；三角形 **`△`**（U+25B3，在 MathML 中一律写作 **`<mo>△</mo>`** 或 **`<mi mathvariant="normal">△</mi>`** 保持正体）；直角三角形 **`<mtext>Rt</mtext><mo>△</mo>`**；圆 **`⊙`**（U+2299）。
   - **运算与单位符号**：负号/减号统一用 **`−`**（U+2212，MathML `<mo>` 内禁用 ASCII `-`）；乘号用 `×` 或 `·`；度数统一用 **`°`**（U+00B0，MathML 中写作 `<mn>60</mn><mo>°</mo>` 或 `<msup><mn>60</mn><mo>°</mo></msup>`，禁止再用圆圈算符 `∘` U+2218）；分秒用 **`′`**（U+2032）、**`″`**（U+2033）；点撇号用 **`′`**（U+2032，禁用直单引号 `'`）。
   - **MathML 标识符规范**：**单个字母单独放入 `<mi>`**（如线段 `AB` 写作 `<mi>A</mi><mi>B</mi>`，三角形 `△ABC` 写作 `<mo>△</mo><mi>A</mi><mi>B</mi><mi>C</mi>`，**严禁 `<mi>AB</mi>` / `<mi>ABC</mi>`**）；函数名（`sin`、`cos`、`tan`）与单位（`cm`、`m`、`s`、`h`）及 `Rt` 必须标 `mathvariant="normal"` 或 `<mtext>`；运算/关系符号（`±`、`×`、`△`）一律用 `<mo>`，**严禁放入 `<mi>`**。
2. **标点与括号规范**：
   - **小问编号**：统一使用**全角中文括号 `（1）`、`（2）`**，二级小问用 **`①`、`②`**；多小问解/证前统一放开头引导词（优先 `解：（1）……`；若各问性质不同如“（1）证明……（2）求值……”，则逐问写 `（1）证明：……`、`（2）解：……`）。
   - **定理依据括号**：统一使用**全角括号**，置于行尾标点之前，字母判定定理正体大写：`（SAS）`、`（SSS）`、`（ASA）`、`（AAS）`、`（HL）`、`（两直线平行，同位角相等）`。
   - **句末标点**：严格沿用人教版实书教材与本项目既有规范——**数学解答正文统一使用实心句点 `.`（或全角实心点 `．` 由渲染器统一映射间距）**；多小问之间非末问收尾用全角分号 `；`，末问收尾用 `.`；**严禁在存储稿中混用 `。` 与 `.`**。
3. **左侧单大括号规范（MathML + LaTeX 标准写法）**：
   - **凡全等三角形三条件、方程组、不等式组、分段函数，一律使用标准单侧左大括号**：
     ```xml
     <math xmlns="http://www.w3.org/1998/Math/MathML" display="block">
       <mrow>
         <mo stretchy="true" fence="true" form="prefix">{</mo>
         <mtable columnalign="left">
           <mtr><mtd><mrow><mi>A</mi><mi>C</mi><mo>=</mo><mi>A</mi><mi>D</mi><mo>,</mo></mrow></mtd></mtr>
           <mtr><mtd><mrow><mo>∠</mo><mi>C</mi><mi>A</mi><mi>B</mi><mo>=</mo><mo>∠</mo><mi>D</mi><mi>A</mi><mi>B</mi><mo>,</mo></mrow></mtd></mtr>
           <mtr><mtd><mrow><mi>A</mi><mi>B</mi><mo>=</mo><mi>A</mi><mi>B</mi><mo>,</mo></mrow></mtd></mtr>
         </mtable>
       </mrow>
     </math>
     ```
   - 对应的 LaTeX 源稿写法统一为 `\begin{cases} AC=AD,\\ \angle CAB=\angle DAB,\\ AB=AB, \end{cases}`（无需手写任何外围闭合 `}`）。
4. **分层语义结构（零侵入兼容现有 `answer_html`）**：
   - 约定采用**语义容器 class**（均属 `SAFE_TAGS`/`SAFE_ATTRIBUTES` 已放行的 `<div class="...">` + `<p>`，完全向后兼容老数据！）：
     - `<div class="answer-key">...</div>`：**简明参考答案区**（选择题仅放字母如 `C`，填空题仅放最终值/多空值，解答题可省略或仅放简短结论）；
     - `<div class="answer-solution">...</div>`：**规范解答/详析区**（不含任何“答案：”重复头衔，直接按教材体例从 `解：` / `证明：` / `作法：` 开始）；
     - 未来如需评分标准，可在步骤行尾使用 `<span class="score-point">2分</span>`（普通导出隐藏，评分标准模式右对齐点线输出）。
   - **零重复前缀原则**：`answer_html` 与 `solution_draft.html` 内部**不再写顶层“参考答案”或“【AI参考解析…】”**；“答案：”/“解析：”标签统一由导出与预览层按场景（卷尾速查表 / 题下详析 / 课堂大屏）自动生成！

---

### 3.2 八类初中数学常见题型标准 HTML / MathML 模板规范

#### 类型 1：选择题（含单项计算/性质/逐项判断）
- **规范要点**：`answer-key` 仅含选项字母；`answer-solution` 给出简洁推导（逐项判别题每项占一行，用 `A.`/`B.`/`C.`/`D.` 对齐），末行以 `故选 C.` 收口；**禁止写网题废话（“本题考查了…是解题的关键”）**。
```html
<div class="answer-key"><p>C</p></div>
<div class="answer-solution">
  <p>解：由全等三角形的对应角相等，得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>∠</mo><mn>1</mn><mo>=</mo><mo>∠</mo><mn>2</mn><mo>=</mo><mn>180</mn><mo>°</mo><mo>−</mo><mn>58</mn><mo>°</mo><mo>−</mo><mn>62</mn><mo>°</mo><mo>=</mo><mn>60</mn><mo>°</mo></mrow></math>.</p>
  <p>故选 C.</p>
</div>
```

#### 类型 2：填空题（单空 / 多空 / 分类讨论多解）
- **规范要点**：`answer-key` 直接放最简最终值（多空用全角分号 `；` 或 `（1）…；（2）…` 分隔；多解用 `或` 连接，带单位时若题干横线后已有单位则不重复写）；`answer-solution` 分步写关键算式，末行 `故答案为 … .`（可省略重复若仅展示详析）。
```html
<div class="answer-key"><p><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mn>29</mn></mrow></math></p></div>
<div class="answer-solution">
  <p>解：将 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>−</mo><mfrac><mn>1</mn><mi>x</mi></mfrac><mo>=</mo><mn>5</mn></mrow></math> 两边平方，得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mfrac><mn>1</mn><msup><mi>x</mi><mn>2</mn></msup></mfrac><mo>−</mo><mn>2</mn><mo>=</mo><mn>25</mn></mrow></math>，即 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mfrac><mn>1</mn><msup><mi>x</mi><mn>2</mn></msup></mfrac><mo>=</mo><mn>27</mn></mrow></math>.</p>
  <p>∴ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><msup><mrow><mo stretchy="false">(</mo><mi>x</mi><mo>+</mo><mfrac><mn>1</mn><mi>x</mi></mfrac><mo stretchy="false">)</mo></mrow><mn>2</mn></msup><mo>=</mo><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mfrac><mn>1</mn><msup><mi>x</mi><mn>2</mn></msup></mfrac><mo>+</mo><mn>2</mn><mo>=</mo><mn>27</mn><mo>+</mo><mn>2</mn><mo>=</mo><mn>29</mn></mrow></math>.</p>
</div>
```

#### 类型 3：代数计算、化简求值与因式分解题
- **规范要点**（对照七上 P53、八上 P129、八下 P15、期中卷 Q17）：以 `解：` 开头；多小问用 `（1）` `（2）` 分段；**每步化简独占一行，使用 `原式=` 及对齐的 `=`（或 `<p class="calc-step">` 缩进对齐）**；化简求值先得最简式，再另起一行写 `当 x=... 时，原式=...`.
```html
<div class="answer-solution">
  <p>解：（1）原式 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mn>2</mn><msup><mi>a</mi><mn>5</mn></msup><mo>+</mo><mo stretchy="false">(</mo><mo>−</mo><msup><mi>a</mi><mn>6</mn></msup><mo stretchy="false">)</mo><mo>÷</mo><mi>a</mi></mrow></math></p>
  <p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mn>2</mn><msup><mi>a</mi><mn>5</mn></msup><mo>−</mo><msup><mi>a</mi><mn>5</mn></msup></mrow></math></p>
  <p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><msup><mi>a</mi><mn>5</mn></msup></mrow></math>；</p>
  <p>（2）原式 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mn>4</mn><msup><mi>x</mi><mn>2</mn></msup><mo>−</mo><mn>1</mn><mo>−</mo><mo stretchy="false">(</mo><mn>4</mn><msup><mi>x</mi><mn>2</mn></msup><mo>−</mo><mn>21</mn><mi>x</mi><mo>−</mo><mn>18</mn><mo stretchy="false">)</mo></mrow></math></p>
  <p class="calc-step"><math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>=</mo><mn>21</mn><mi>x</mi><mo>+</mo><mn>17</mn></mrow></math>.</p>
</div>
```

#### 类型 4：解方程（组）与不等式（组）题
- **规范要点**（对照七上 P128、七下 P92/P139、八上 P165–166、九上 P8/P12）：
  - 方程组用左侧 `{` + 右侧 `①` `②` 编号，步骤写 `由①，得` / `①×2+②，得`，最终解必须写成**左侧单大括号形式**；
  - **分式方程必有独立 `检验：` 段落**（代回最简公分母判非零或判增根无解）；
  - 一元二次方程两根写下标 `<msub><mi>x</mi><mn>1</mn></msub>`、`<msub><mi>x</mi><mn>2</mn></msub>`，无实根先写 `Δ=b²−4ac=...<0`；
  - 不等式组分别解 `①` `②`，必要时配数轴 `<svg>`，末行给出公共解集。
```html
<div class="answer-solution">
  <p>解：方程两边乘 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo stretchy="false">(</mo><mi>x</mi><mo>−</mo><mn>3</mn><mo stretchy="false">)</mo></mrow></math>，得</p>
  <math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mrow><mn>2</mn><mi>x</mi><mo>=</mo><mn>3</mn><mi>x</mi><mo>−</mo><mn>9</mn><mo>.</mo></mrow></math>
  <p>解得 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>=</mo><mn>9</mn></mrow></math>.</p>
  <p>检验：当 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>=</mo><mn>9</mn></mrow></math> 时，<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo stretchy="false">(</mo><mi>x</mi><mo>−</mo><mn>3</mn><mo stretchy="false">)</mo><mo>≠</mo><mn>0</mn></mrow></math>.</p>
  <p>所以，原分式方程的解为 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>x</mi><mo>=</mo><mn>9</mn></mrow></math>.</p>
</div>
```

#### 类型 5：几何证明与推理计算题（平行线 / 全等 / 四边形 / 圆 / 相似）
- **规范要点**（对照七下 P14/P23、八上 P33、八下 P57/P60/P77、九上 P151、九下 P11、期中卷 Q18/Q22/Q24）：
  - 证题用 `证明：`，求角/求边长用 `解：`；添辅助线首行先写 `如图，连接 …` / `延长 … 至点 …，使 …` 并配辅助线图（虚线表示辅助线）；
  - **严格采用逐行 `∵`/`∴` 逻辑阶梯**；
  - **全等判定严格采用“在△…和△…中，+ 块级三行左大括号 `{` + `∴ △…≌△…（SAS）.`”**（依据全角括号、正体大写，位于句点之前）。
```html
<div class="answer-solution">
  <p>证明：∵ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>A</mi><mi>B</mi></mrow></math> 平分 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>∠</mo><mi>C</mi><mi>A</mi><mi>D</mi></mrow></math>，</p>
  <p>∴ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>∠</mo><mi>C</mi><mi>A</mi><mi>B</mi><mo>=</mo><mo>∠</mo><mi>D</mi><mi>A</mi><mi>B</mi></mrow></math>.</p>
  <p>在 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>△</mo><mi>A</mi><mi>B</mi><mi>C</mi></mrow></math> 和 <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>△</mo><mi>A</mi><mi>B</mi><mi>D</mi></mrow></math> 中，</p>
  <math xmlns="http://www.w3.org/1998/Math/MathML" display="block">
    <mrow>
      <mo stretchy="true" fence="true" form="prefix">{</mo>
      <mtable columnalign="left">
        <mtr><mtd><mrow><mi>A</mi><mi>C</mi><mo>=</mo><mi>A</mi><mi>D</mi><mo>,</mo></mrow></mtd></mtr>
        <mtr><mtd><mrow><mo>∠</mo><mi>C</mi><mi>A</mi><mi>B</mi><mo>=</mo><mo>∠</mo><mi>D</mi><mi>A</mi><mi>B</mi><mo>,</mo></mrow></mtd></mtr>
        <mtr><mtd><mrow><mi>A</mi><mi>B</mi><mo>=</mo><mi>A</mi><mi>B</mi><mo>,</mo></mrow></mtd></mtr>
      </mtable>
    </mrow>
  </math>
  <p>∴ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>△</mo><mi>A</mi><mi>B</mi><mi>C</mi><mo>≌</mo><mo>△</mo><mi>A</mi><mi>B</mi><mi>D</mi></mrow></math>（SAS）.</p>
  <p>∴ <math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mo>∠</mo><mi>C</mi><mo>=</mo><mo>∠</mo><mi>D</mi></mrow></math>.</p>
</div>
```

#### 类型 6：尺规作图与网格/坐标作图题
- **规范要点**（对照八上 P37/P40/P49、期中卷 Q19/Q20/Q25、第 11 周 Q22）：
  - **必须附带清晰的解答图**（受管 `/assets/<hash>.png|svg` 或经渲染器支持的独立 `<svg>`），尺规作图保留圆规弧痕，网格作图保留坐标轴、刻度与网格线，辅助连线用虚线；
  - 要求写作法时以 `作法：如图.` 领起，用 `（1）` `（2）` `（3）` 逐段陈述（不用易丢编号的 `<ol>`），末句必含明确结论句（**`则△ABC 即为所求作的三角形.`** / **`如图所示，点 P 即为所求.`**）。

#### 类型 7：列方程（组）/ 解直角三角形实际应用题
- **规范要点**（对照七上 P133–134、九上 P20、九下 P52–53）：
  - 严格执行 **“设—列—解—检—答”五步闭环**：
    1. `解：设 …… 为 x（单位）`（注意设未知数带单位，方程中不带单位）；
    2. `根据题意，列得方程（组）` + 独立块级方程；
    3. `解方程，得 x₁=...，x₂=...`；
    4. **检验与取舍**：分式方程验分母非零且符合题意；二次方程舍去负根写 `（不符合题意，舍去）`；三角函数近似值按题干保留小数位数并写 `≈`；
    5. 独立 `答：…… .` 段落收尾。

#### 类型 8：函数图像/待定系数法与统计概率题
- **规范要点**（对照八下 P120/P123/P132/P170、九上 P52、九下 P110–113）：
  - **一次/二次函数**：待定系数法用 `设……，代入得` + 块级 `{` 方程组 + 注明自变量取值范围（如 `0<x<10`）；作图题配标准白底黑线 `<table>` 取点表 + 坐标图像；最值题写明顶点坐标或对称轴与取值范围验证；
  - **统计题**：均值 `<mover accent="true"><mi>x</mi><mo>¯</mo></mover>`、方差 `<msup><mi>s</mi><mn>2</mn></msup>` 列出计算式，末段给“均值+稳定性”比较结论；
  - **概率题**：两步实验配标准 `<table>` 二维列表，三步及以上实验配树状图 `<svg>`，明确写出“共有 n 种等可能结果，其中满足事件 A 的有 m 种，∴ `P(A)=m/n=...`”。

---

### 3.3 最小可行改造路线（按收益与风险分三期落地）

坚持“修公共算法、保护冻结数据与协议向后兼容、最小改动闭环”原则：

#### 第一期（P0 止血，纯程序侧修复，零数据库迁移）
1. **解除门禁死锁（[quality.rs](file:///D:/Lab/1/crates/core/src/retrieval/quality.rs#L70-L81)）**：
   - 在 `balanced_math()` 中识别 MathML 单侧左大括号结构（`<mrow><mo fence="true">{</mo><mtable>...</mtable></mrow>` 或 `<mfenced open="{" close="">`），在结构树层跳过该单侧 `{` 的右括号配对要求，同时继续严查普通 `()`、`[]` 和非 `mtable` 的孤立 `{`。
2. **打通内联 `<svg>` 全端渲染（[adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs)、[classroom/engine.rs](file:///D:/Lab/1/crates/render/src/classroom/engine.rs)）**：
   - `adapter.rs::visit()` 新增 `node.tag == "svg"` 分支：直接复用 [svg.rs](file:///D:/Lab/1/crates/render/src/svg.rs#L112-L130) 的 `svg_to_print_png`（Word）与 `svg_to_vector`（PDF），转为 `Block::Figure` 正常落版，并按答案配图合理上限宽度（如 `width_mm.min(90.0)`）等比缩放；
   - `classroom/engine.rs::Builder::safe()` 为 `<svg>` 子树放行与 [question_edit.rs](file:///D:/Lab/1/crates/core/src/question_edit.rs#L18) 一致的安全 SVG 几何属性（`viewBox/d/x/y/x1/y1/x2/y2/cx/cy/r/rx/ry/points/fill/stroke/stroke-width/transform/xmlns`，仍阻断 `url(...)` 外部引用），使课堂 HTML 立即正确显示所有 15 幅已有答案图！
3. **修复 OMML 块级公式、大括号与列表兼容（[adapter.rs](file:///D:/Lab/1/crates/render/src/adapter.rs)、[math.rs](file:///D:/Lab/1/crates/render/src/math.rs)、[fonts.rs](file:///D:/Lab/1/crates/render/src/fonts.rs)）**：
   - `adapter.rs` 识别 `<math display="block">` 输出 `Block::Formula`（仅当段落无同行前后文时）；对 `<ol>`/`<ul>`/`<li>` 自动注入序号/项目符号前缀，防止步骤编号消失；
   - `math.rs:891` 放宽左大括号识别：`<mrow>` 中首个 `<mo>{</mo>` 后紧跟 `<mtable>`（无论是否漏写 `fence="true"`、且允许末尾跟单个逗号/句点 `<mo>`），均正确生成可伸缩 `<m:d>`；
   - `fonts.rs::upright_text_symbol` 增补 `△`、`∠`、`⊥`、`∵`、`∴`，并将 `⟂`（U+27C2）归一化渲染为正体 `⊥`；
   - 在 `retrieval::validate_draft()` 与 `content_exchange::validate_answer_html()` 中统一接入 `math_bank_render::validate_formula_html`，提前拦截 `menclose`/`mathvariant="bold"` 等导出不支持的标签属性。
4. **修复课堂答案页溢出截断（[classroom/engine.rs](file:///D:/Lab/1/crates/render/src/classroom/engine.rs#L799-L806)、[classroom/style.html](file:///D:/Lab/1/crates/render/resources/classroom/style.html)）**：
   - 为答案页添加专属类 `.slide.answer-slide`：将字号适度收至 `28px`、行高 `1.5`，允许 `.answer-slide .qtext` 纵向触控滚动（`max-height:660px; overflow-y:auto; touch-action:pan-y;`）或按段自动分页，并在顶栏提供“返回原题”直达按钮，彻底消除底部内容被硬截断的问题。

#### 第二期（P1 体验跃升，兼容旧数据的简答/详析分层与导出模式）
1. **消除标题叠加、视觉区分答案区、清除计算题教师版空行**：
   - `print_content/prepare.rs` 接收 `teacher: bool`，教师版跳过 `configure_calculations_in` 注入空白 `calculation-space`；
   - `docx.rs` / `html.rs` 升级答案样式：`QuestionHeading` 加粗并设专属样式（或行内加粗 `【参考答案】` / `【解析】`），若答案首段已含 `答案：` / `【AI参考解析…】` 则自动去重合并，不再堆叠 2–3 行标题；答案段落增加轻量左缩进或左侧竖线区分题干。
2. **新增教师版导出排布选项（零破坏向后兼容）**：
   - 在 `ExportRequest.settings` 增加可选枚举 `answer_layout`：`inline_full`（默认，题下详析）、`end_compact`（卷尾集中：按 `八上期中试卷.pdf` 范式自动从 `.answer-key` 或首句提取**选择题横向速查表 + 填空题三列简答 + 解答题分步标准答案**）、`end_full`（卷尾完整详析）；
   - 老数据即使未拆 `.answer-key`/`.answer-solution` 也可按保守规则回退提取选择字母与短答案，不强制重写历史库；
   - 同步在 [SourceCatalog.tsx](file:///D:/Lab/1/frontend/src/features/library/SourceCatalog.tsx#L142) 开放“学生版/教师版”切换开关。

#### 第三期（P1/P2 制包与内容生产标准化）
1. **统一文档与 AI 制包提示词**：同步更新 [项目AI填写说明.md](file:///D:/Lab/1/项目AI填写说明.md)、[content/README.md](file:///D:/Lab/1/content/README.md) 与 [retrieval.md](file:///D:/agent/skills/create-math-data-package/references/retrieval.md)，嵌入上述 8 类题型 HTML/MathML 范本，废止“单 `<p>` 散文墙”和“多字母 `<mi>AB</mi>`”，明确 `∵`/`∴` 逐行、`{` 三行大括号、分式方程 `检验：` 与作图配图要求。
2. **增强 `quality.rs` 体例静态提示（warning / gate 分级）**：增加对多字母 `<mi>`、`<mi>` 内嵌算符、`⊥`/`⟂` 与 `°`/`∘` 混用、单 `<p>` 超长证明墙、分式方程漏 `检验：` 的校验提示，在制包阶段就把格式规范守牢。
3. **前端编辑预览升级**：将 [QuestionEditor.tsx](file:///D:/Lab/1/frontend/src/features/editor/QuestionEditor.tsx) 等处的答案预览改用 `autoHeight` 与印刷一致字体，并提供一键插入“三行全等大括号 / 方程组 / `∵`/`∴` / 检验块”模板按钮。
