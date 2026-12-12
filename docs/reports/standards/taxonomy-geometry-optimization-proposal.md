# 教材大纲、补标与几何类题推荐联合研究方案

研究日期：2026-12-03。范围：`D:\Lab\1` 当前工作区代码、指定开发库的只读查询、指定《八下教材.pdf》及反馈截图。本文是研究设计，不是实现或上线验收。

## 1. 结论与必须先澄清的事实

建议采纳老师的核心诉求：**老师日常只看“人教版教材内容”，不再维护另一套“大知识点→细考点”体系；后台保留少量、可解释、带证据的题目任务和关系特征，用于判断是否真能配练。** 教材归属解决“教到哪里、在哪里找题”，任务和条件证据解决“这两题能不能练同一种能力”。两者不能相互替代。

优先修复公共推荐证据和放行门槛，同时把教材目录与来源目录建立映射；不要先全库换标签，再期待 BM25 自然变好。几何证据不足时允许推荐为空，另外提供用户主动展开的“同教材内容浏览”。推荐数量与推荐质量必须分开统计。

本次核验发现三处与简报或历史状态不同，后续决策必须以此为准：

- 当前库确有 **2,139 题，但 Q2449 不存在，最大 ID 为 2414**；周末作业仅见第 1、2、4、5、6、7、8、9、10、11 周以及月考、期中卷，没有第 13 周。因此 Q2449→Q2240 的“25 个词项、3 种结构”是本人已查看截图的历史观察，不是当前库 API 重放结果。Q2240 当前库存在。
- 当前 **2,139/2,139 题 knowledge 非空，842/2,139 题 methods 非空，1,297 题方法为空**。不是旧状态的“970 题缺知识点、方法全空”。所有知识字符串均可映射到当前 taxonomy_labels；这是可解析率，不是标注正确率。
- 种子文件与当前库权威词表均为 **28 topic、192 subtopic、67 method、3 domain、7 method_group，共 297 条**；不是 196 细考点。已实际使用的词条为 120 subtopic、21 topic（含继承）、47 method，其中强方法 40 种、弱方法 7 种。

## 2. 研究证据、方法与可信边界

### 2.1 数据与保护措施

仅连接 `dev-runtime/test-data/workspace/bank.sqlite3`，Python sqlite3 使用 `file:///D:/Lab/1/dev-runtime/test-data/workspace/bank.sqlite3?mode=ro`、`PRAGMA query_only=ON` 和只读事务。没有打开程序 Workspace，没有调用可能初始化或重建投影的入口，没有读取正式 `data/`，没有打开另一个开发根目录。

库文件研究前后 SHA-256：`d5409d6c393cffcb4b5193c3a5cdfe71c0b706b302f1c12cba0d3994810bbc10`。`workspace_meta` 为 `projection_version=5`、`revision=43`、`catalog_revision=4`；当前代码 projection VERSION 也是 5。`question_documents` 与 `question_tags` 均覆盖 2,139 个题目身份，`practice_materials` 5 条。题篮 11、错题 5、快照 0。当前 2,139 题 reviewed 和 answer_reviewed 均 false；49 题 answer_html 非空。不能从这些标志推断历史上从未人工看过，更不能把现有标签当作金标准。

| 来源章 | 题数 | 方法非空 | 不同 lesson 数 |
|---|---:|---:|---:|
| 第14章 全等三角形 | 231 | 118 | 15 |
| 第15章 轴对称 | 245 | 105 | 15 |
| 第16章 整式的乘法 | 360 | 102 | 15 |
| 第17章 因式分解 | 165 | 41 | 10 |
| 第18章 分式 | 300 | 130 | 16 |
| 第19章 二次根式 | 226 | 41 | 12 |
| 第20章 勾股定理 | 178 | 77 | 10 |
| 第21章 四边形（1） | 137 | 48 | 8 |
| 周末作业 | 297 | 180 | 12 |

各行知识非空数均等于题数。章只是来源分组，不能据此认定该章每道题都只属于代数或几何。

### 2.2 复现方法与限制

读取现有 `question_documents/question_postings/question_formulas/question_tags/taxonomy_terms`，按当前 Rust 的 tags、lexical、formulas、tier、score、排序和重印去重规则编写临时 Python 复算器。采用当前库投影，不重做 HTML 投影，避免解析器差异混入排名研究。复算脚本附于本文末尾，临时文件交付前删除。

复算覆盖 16 个实际存在的源题：1、120、300、500–506、700、1000、1900、2000、2100、2240；每题分别保留标签与只在查询计算中关闭标签（32 组）。关闭标签用于隔离 text_fallback 机制，不是“当前库确有无标签题”的统计。没有执行 Rust 正常 API 或 GUI 端到端回放，故所有下述名次都称**代码公式复算名次**。浮点末位不作产品保证。

另用独立 SQL 交叉核对：500/505 共享词项 23；2100/2228 共享 skeleton 2；T22.05 不带例题反查的候选数 221，均与复算器一致。没有全库人工相关性标注，不报告几何总体准确率、代数总体准确率，也不宣称算法优化已实测有效。

### 2.3 当前代码定位

| 文件与位置 | 核验的机制 |
|---|---|
| `content/knowledge-taxonomy.seed.json` | 28/192/67；跨人教、苏科概念聚合；textbook_refs 是字符串参考 |
| `crates/core/src/taxonomy.rs:71,179,203` | 固定 Domain→Topic→Subtopic 与 MethodGroup→Method；已有 authority 表时不重播 seed；别名歧义不映射，保留 former_names |
| `crates/core/src/projection.rs:313,366` | 原字符串标签仍供搜索筛选；按 taxonomy_labels 解析；细考点继承 topic；课程目录没有自动成为检索标签 |
| `crates/core/src/projection/document.rs:25,78,111,207` | 汉字二元词；数字字母归一结构；图片 alt 入文本；pages 优先，最后才回退 plain_text |
| `crates/core/src/practice_matching.rs:114,160,198,264,289,343` | 整题标签、BM25、公式结构召回；三层分级与排序 |
| `crates/core/src/recommendations.rs:7` | limit 1–50；按 difficulty 比大小生成“巩固/同类/提升”，不是解法验证 |
| `crates/core/src/taxonomy_workflow.rs:70,118,133,141,154,268` | 反查不同于推荐门槛；批量补标验证 source_key/revision，事务冲突整批回滚 |
| `frontend/src/features/taxonomy/{TaxonomyWorkspace,TermPicker,ReverseLookup,TermForm,terms}.tsx/.ts` | 领域树与强弱方法术语暴露给老师；反查显示 100 条，勾选追加 |
| `frontend/src/features/library/{Library,SourceCatalog}.tsx` | 来源目录、知识字符串过滤和标签展示 |
| `frontend/src/features/editor/QuestionEditor.tsx:237,323` | 自由标签输入+词表选择，编辑页也展示同一推荐 |
| `frontend/src/features/mistakes/{MistakePractice,PracticeCoverage}.tsx`；`crates/core/src/mistake_practice.rs:161,259` | 错题复用 rank；已有完全/部分/不对应评估及版本、错因上下文过期机制 |
| `frontend/src/shared/types.ts:8` | focused 文案为“细考点高度相似”；topic_related 为“同大知识点参考” |
| `数据包协议.md:11,25,62`；`course_merge.rs:20,307`；`course_validation.rs:641,719`；`library_package.rs:264` | 课程 v3、知识方法字段、来源目录、当前全库导出边界 |
| `backup_validation.rs:131,194,361,726`；`backup_restore.rs:416` | authority 词表备份校验、旧备份补初始化；新增表不能只改运行库 |

仓库搜索 `action_spec/textbook_refs` 在核心代码仅见 taxonomy 数据结构；当前 rank 没有执行动作规范，也不按教材引用推导语义。“强方法”是标签权重，不是步骤已验证证明。

## 3. 根因诊断

### 3.1 未标/缺标：背景和表示结构冒充数学任务

`frequencies` 对连续汉字做相邻二元切分，不做任务实体识别。`informative` 仅要求长度≥2且不全是数字。“平面、面直、直角、角坐、坐标、标系”等背景词与“最小、最短、垂直”等任务条件没有层级差异；AB 这类多字母线段名也被当成 informative。字母命名变化可以改变相似度，语义无关的背景一致反而能抬升排名。

尤其是 `document.rs:134` 将图片 alt 加入文本。500 与 505 共 23 个词项中有“综合、合与、与实、实践、最短、短路、路径、径问、问题、原第、页数、数学、学图、图形”等。505 的图像 alt 实际为“综合与实践：最短路径问题：原第2页数学图形”，四张选项图重复该文本。来源课时、页码、模板图注从旁路进入题干，增加 BM25 tf；不能把这 23 个词项解释成 23 条数学相似证据。应隔离字段，不修改原始 alt 或题目正文。

公式提取的根因不仅是“权重太高”：`Document::visit` 遇到 math 即把 has_operator 置 true，mrow 等结构标记也能置 true。`symbols` 把所有字母映为 var、数字映为 #。推荐端虽过滤单个孤立变量/数字，却仍保留多字母 mrow、点坐标、线段长度等普通条件结构。Q2240 投影实际包含：

```text
<4:mrowt3:vart3:vart3:vart3:var>4:mrow
<4:mrowt3:vart3:var>4:mrow
<4:mrowt3:vart3:vart1:=t1:#>4:mrow
<4:mrowt3:vart3:vart1::t3:vart3:vart1:=t1:#t1::t1:#>4:mrow
```

AOBC 之类点名串可以满足 operands≥3；OA=6 与 PQ=2 的参数赋值会合并。所谓“distinctive”只检查 operands≥3 且 IDF≥2，没有数学操作类型判定。少见的 HTML 分组结构也可能因高 IDF 被当成强特征。mrow 边界保留又使语义相同的公式因排版不同难以匹配。应把“字面指纹”“代数操作结构”“几何条件事实”拆开。

当前 lexical 放行同时要求：词项≥3、informative≥2、informative IDF 覆盖≥0.22、全部 IDF 覆盖≥0.22、BM25/查询总 IDF≥0.18。structure 则要求 distinctive_shape，且 informative≥2/覆盖≥0.22，或源 informative≤2/结构加分≥3。数字看似保守，但 informative 定义失真，不能阻止背景型假阳性。

截图源题是定长 PQ 动线段周长最小化；去掉常量 AE 和 PQ 后，需用平移消去定长偏移，再利用反射/直线最短定位 P。按截图 P 在 Q 左侧，E 左移 2 成 (6,2)、A 关于 x 轴反射成 (0,-4)，连线与 x 轴交于 x=4，可解释该题核心。Q2240 是已知平行四边形和长度比求坐标，没有待优化目标。双方“坐标系、原点、线段等于数字”只说明表示背景，无法证明可配练；增加教材标签也不能自动识别这个区别。

### 3.2 已标：共享任何宽标签可绕过任务一致性

当前 focused 条件为：有共同 subtopic，且有共同强方法；**或者**共同 subtopic 的 IDF≥2，且 lexical 成立并总覆盖≥0.35，或 structure 成立。没有要求主任务相同，也不区分该标签属于哪一问。有共同 topic 就直接进入 topic_related，无文本最低要求。分层后优先级严格是 focused→topic_related→text_fallback，再按分数排序；高文本分不能跨越层级。

score = BM25 + min(shape_bonus,12) + specific_idf（focused）/0.5 specific_idf（其他层）+ min(0.1×弱方法数,0.3)。继承 topic 不加第二票这一点合理，但“拥有共同 topic 就有资格”的粒度仍过粗。强方法可以绕过 lexical，错误/过宽方法标签会直接放大错误。`row` 返回 original_scope/candidate_scope 都为整题，step 为空，不能表达“仅第2问②相关”。

真实例证（名次为复算、默认保留标签）：

| 源→候选 | 名次、层级 | 题意差异及结论 |
|---|---|---|
| 1→2276 | 第3，focused，44.12 | 源是全等三角形对应角，候选是等腰三角形给一个角求底角并分类；共用“内角和与外角”可成为相关能力，但不足称整题高度相似 |
| 2240→1188 | 第4，focused，46.65 | 源为平行四边形坐标计算；候选为动态等距、45°、全等证明与坐标综合。仅共同“按几何条件求未知顶点坐标”，不能覆盖原题训练路径 |
| 2100→2228 | 第4，focused，23.03 | 源为三边/高求三角形周长并注意高的位置；候选为四个中点围成四边形，依赖中位线加勾股。共享“勾股直接求边”与2结构，关键构造不同 |
| 505→352 | 第8，topic_related，32.68 | 造桥最短路→辨认轴对称图形，明显不能当类题；都是 T22 图形变换 |
| 300→335 | 第1，topic_related，78.23 | 垂直平分线判定证明→全等/垂平性质求角；虽同领域，不是同训练目标 |
| 501→80 | 第3，focused，71.32 | 两题均为等边三角形、中线/高上动点到顶点及边中点距离和最小，属于应保留的正例 |
| 502→503 | 第1，focused，134.88 | 两条边界依次到访最短路，有相近方法；返回同点/不同终点不同，宜注明差异 |

前三个是最高层的粒度问题，后两种低层候选不能都算算法“谎称同方法”，但它们进入“相似练习”流程仍产生老师负担。文案降级必须配合默认入口的门槛与分区，单纯改名不够。

### 3.3 500–506 分裂：两类真实方法，缺一个共同教材入口

500–504 都有“利用轴对称求折线最短路径”和“轴反射化折线为直线”；505–506 仅有“图形平移的性质与作图”，methods 为空。505/506 是跨河定长桥平移消去固定路段，不能为“统一”而强塞轴反射标签；现有标注并非这部分全部错误，而是教学活动归属和求最短路径任务没有独立表达。

500→505 排第24、topic_related（94.67），不在默认12条；505→506 第一 focused（133.47），505→500 第二 topic_related（97.09）。501 的同模型题80只排第3，前两位是504和500，来源 alt 与多问整题聚合可干扰排序。只用大纲能把500–506收进同一活动，但仍须区别单边界反射、双边界反射、平移消桥、平移加反射、作图与数值求最小值。

### 3.4 去标签模拟与代数边界

| 源题（仅关闭查询标签） | 返回数 | 前列现象 |
|---|---:|---|
| 2100 | 86 | 第1是1301，垂直平分线周长代换，源是勾股+高求周长；共享“周长”及字母数值造成假阳性 |
| 2240 | 37 | 第1是2018，勾股求距离后估算横坐标区间；背景比核心操作更显著 |
| 300 | 157 | 第1是320，角平分线/HL多问关系，不是垂平线判定主任务 |
| 120 | 0 | 源双等距作图；有标签时392是合理相关候选，去标签后召回不足 |
| 1000 | 0 | 分式乘除运算也会漏召；不能宣称代数已完全可靠 |
| 1900 | 199 | 根式题会被完全平方式/幂计算等干扰，详见附录运行方法 |

代数“还可以”是教师反馈，不能升格成无条件准确性结论。机制上，代数的训练动作经常直接出现在公式树和“化简、求值、分解”中；几何条件在图和关系链中，表面符号重合更弱。已标代数正例：700 是先化简再求值，前五为773、719、1263、1631、1282，均属于整式运算化简求值的相近任务；但部分为多问或条件求值，仍须界定覆盖。应保留代数操作指纹，不能对整个库统一删数字、删公式或强制只同小节检索。

### 3.5 反查旧库：宽检索被包装成补标候选

`taxonomy_reverse_lookup` 的显式检索词来自词名+aliases+用户关键词，经同样二元分词，词项 BM25 全权重；例题非显式词仅在 df≤max(0.25N,2) 时加0.25倍；共同任意 skeleton 加0.8×min(数量,4)；同父 topic 加0.5。入选 OR 条件：同父 OR 任意结构 OR 任意显式词 OR ≥2例题词。这里**没有**推荐端孤立变量/数字结构过滤，没有目标、条件、覆盖或反例约束。

以 T22.05“利用轴对称求折线最短路径”反查：

- 不加例题：221 候选。前十为505、506、2078、2077、2015、1612、344、355、398、402。
- 加例题500：744 候选。前十为505、506、361、402、398、346、352、355、399、350。
- 其中2078是圆桶表面最短路、2077与2015是长方体展开；344/355/398/402是轴对称性质或画对称轴，不是反射折线最值。505/506相关于“最短路”大任务，但直接追加指定的“利用轴对称”仍未获证据支持。

这不等于程序自动写错：前端明确要求勾选，后端 source_key/revision 校验和整批冲突回滚是正确保护，应保留。问题是老师为了追加一个细词要检查数百题，且解释把词项/结构数量当作主要依据；反查噪声经人工疲劳确认后进入标签，再被 focused 使用，形成反馈风险。

## 4. 教材核对与“只用大纲”的能力边界

### 4.1 所给八下 PDF 的亲自核对

原文件路径见任务简报；PyMuPDF 实读204页，总文本提取字符0。看过封面、PDF物理4–6页目录、物理25/48/91/117/145/195页章小结，以及21章相关正文。另从原 PDF 渲染物理2、65、69、78、81、82、83页，确认版权信息与具体层级。以下书页号为印刷页，物理页=书页+6（正文范围）。原PDF SHA-256：`de5c2746d9fc934c59be87d469cc629250360b69a525c919bc70db9636d0d23f`。

| 章 | 核验的正式节名 | 起始书页 |
|---|---|---|
|19 二次根式|19.1 二次根式及其性质；19.2 二次根式的乘法与除法；19.3 二次根式的加法与减法|2、6、13|
|20 勾股定理|20.1 勾股定理及其应用；20.2 勾股定理的逆定理及其应用|23、34|
|21 四边形|21.1 四边形及多边形；21.2 平行四边形；21.3 特殊的平行四边形|46、55、68|
|22 函数|22.1 函数的概念；22.2 函数的表示|90、100|
|23 一次函数|23.1 一次函数的概念；23.2 一次函数的图象和性质；23.3 一次函数与方程（组）、不等式；23.4 实际问题与一次函数|114、117、127、131|
|24 数据的分析|24.1 数据的集中趋势；24.2 数据的离散程度；24.3 数据的四分位数；24.4 数据的分组|149、168、176、182|

目录同时含阅读与思考、信息技术应用、探究与发现、数学活动、小结，及“综合与实践 音乐与数学”(143)、“综合与实践 学生体质健康调查与分析”(193)，不能只保存有数字编号的章、节。

21.2.1“平行四边形及其性质”(55)、21.2.2“平行四边形的判定”(59)、21.2.3“三角形的中位线”(63) 已在正文核实。21.3.1“矩形”(68)、21.3.2“菱形”(72)、21.3.3“正方形”(75) 的正文标题均核实。21章小结展示四边形→平行四边形→矩形/菱形→正方形的关系，同时提及中位线与性质/判定；这是一张概念关系图，不是“同模型题”的判据。

版权页能看到“2024 年 月第 版”、印厂和日期占位、ISBN未填完整。本次可确认该用户提供文件内容，**不能仅据此认证其为正式发行定稿或确定具体印次**。实施时保留文件哈希、页码和 verified_by；与学校实际使用版本核定后发布目录，不悄悄用网上旧版覆盖。

### 4.2 全套结构对照与外部资料可信度

本次没有六册全套原书，只有八下原 PDF。其余册次做公开目录交叉查阅，供架构边界研究，不能宣称“六册每个子节均亲自查过原书”。主要章框架如下：

| 册次 | 新体系章框架 | 核验级别 |
|---|---|---|
|七上|1有理数、2有理数的运算、3代数式、4整式的加减、5一元一次方程、6几何图形初步|当前seed引用+公开目录线索；6章另有教育部精品课名单佐证；全册原书待核|
|七下|7相交线与平行线、8实数、9平面直角坐标系、10二元一次方程组、11不等式与不等式组、12数据的收集、整理与描述|seed引用与公开教辅目录对照；不是七下13章三角形；原书待核|
|八上|13三角形、14全等三角形、15轴对称、16整式的乘法、17因式分解、18分式；独立综合实践含最短路径|公开目录+当前开发库14–18章实证；原书待核|
|八下|19–24如上表|所给原PDF目录及部分正文亲自核验|
|九上|25一元二次方程、26二次函数、27反比例函数、28旋转、29圆、30直线与圆的位置关系|公开新版目录交叉；原书待核|
|九下|31相似、32锐角三角函数、33投影与视图、34随机事件的概率|公开新教材目录线索；原书及正式版次待核，不以旧28章等直接映射|

来源：教育部[2024年国家课程教学用书目录](https://www.moe.gov.cn/srcsite/a26/s8001/202408/W020240805496325238752.pdf)只证明人教版七上至九下系列，不证明逐章名称；[教育部精品课名单](https://www.moe.gov.cn/jyb_xxgk/s5743/s5744/A06/202506/W020250625697282575780.pdf)第250页可对照七上6章。其他目录来自[八上目录](https://time.dzskb.com/rjbsx8sc-2024.html)、[八上新教材目录](https://www.51jiaoxi.com/sx/tb_b3002634/p4/)、[七下12章](https://libremath.cn/textbook/renjiao-qixia-shu-ju-de-shou-ji-zheng-li-yu-miao-shu/)、[九上目录](https://sc.dzskb.com/rjbsx9sc-2024.html)、[九下目录](https://jx.panqjy.cn/kejian/shuxue/czrjbjnjxc-c4099483/)。这些均属二手目录，本次检索可见内容，不作为技术算法依据。

检索中实际出现同一“2024”标识页混有旧13章轴对称、旧25章概率；另有文章把锐角三角函数写作33章，与新版目录32章冲突。故不能只依赖网页标题年份，也不能把本项目 seed 的 textbook_refs 自证为权威。只上线已核定册次，其他册次允许“草案/待核定”。

### 4.3 老师建议应采纳什么，不能承诺什么

现词表跨版本重组，T22同时含平移、轴对称、旋转、中心对称，分散在不同年级册次；“大知识点”不是老师实际课时。类似“勾股定理的面积验证与直接求边”“尺规作过直线上外点平行线及圆的切线/圆心”把不同动作合在一条。老师需要重新学习词表、重复标已在课时目录中的内容，还要理解强弱方法与核心/拓展。减负诉求有代码和样本依据，应采纳。

只用章→节→子节能够：统一课堂语言、按进度选题、批量映射明确课时、少一次重复标注、把500–506放回同一教材活动。但不能：

1. 为周末卷自动选择唯一教学位置；跨章综合题需要多个内容关联且保留来源。
2. 区别同节内判定/性质、证明/计算、单动点/定长动段、折叠/格点/展开。
3. 让“同章相关”变成“同方法配练”，或辨认仅某小问对应。
4. 识别图中未转录的垂直、相等、点在线段内部等条件。
5. 自动继承旧细标签的全部信息或保证代数推荐不降质。

## 5. 主方案与架构备选

### 5.1 三种选择

| 方案 | 优点 | 代价/风险 | 建议 |
|---|---|---|---|
|A 只保留教材大纲，完全删除语义标签|界面最简单、目录工作最少|同小节多模型不可分；综合题难归类；代数细粒度能力丢失；仍需文本算法|只适合“按教材浏览”，不适合作为本次类题修复终点|
|B 教材大纲主入口 + 后台证据特征 + 可选教师确认|教师熟悉、来源自然归位、推荐可解释、旧信息可保留|需要独立课程内容层和保守推荐门槛|主推荐|
|C 维持原词表，扩到更多几何模型并强制逐题补标|改动相对集中，短期部分改善|老师负担更重；标签边界越扩越乱；噪声反查仍在|不推荐，最多作为迁移后台兼容层|

B 并不要求老师学习另一套隐藏词表。日常界面显示“教材内容：八上→综合与实践 最短路径问题”；推荐卡给一句事实解释，例如“两题都是在线段上移动一点，使到两个定点的距离和最小”，可选“是/不是/仅部分对应”。默认无需手工填写“模型名”。研究人员后台可维护规范，但不能以黑箱强标签替代证据。

### 5.2 数据层分离，不能硬塞进现有两层 taxonomy

保留来源目录 `catalog_path/chapter/lesson/source_key`。另加版本化教材树：版本/学制/册次→章→节→可选子节，允许非编号活动节点。课程教辅“第1课时、第2课时、拓展、阶段测评”是来源组织，不是新增教材子节。稳定 node_id 与显示编号分离；重命名保留旧显示名与映射日志。

建议新增 authority：`curriculum_editions`、`curriculum_nodes`、`catalog_curriculum_bindings`、`question_curriculum_links`。名称仅为设计，不是当前已有表。关联含 node_id、role（主要/辅助）、scope（整题/小问）、来源（已核定课时继承/教师确认/迁移候选/AI候选）、依据、版本。算法特征放可重建 projection，人工确认和映射记录是 authority，二者备份策略不同。

现 taxonomy.validate 只支持固定两种父子链，kind/ID 在 update 中不可变。不要把 Domain 改名成年级、Topic 改成章而假装支持完整树；也不要删除 taxonomy_terms 以强制重播种子。旧标签原文、ID、former_names 全保留为 legacy evidence，迁移期间只在高级面板查看。

来源映射要按稳定完整 catalog 身份匹配，而非正则抓到“21.2”就生效：

- “21.2.1 第1课时 平行四边形的性质”“第2课时…应用”→教材21.2.1，同章不同课时保留原来源；“阶段训练（21.2）”→节范围，不能给每题继承21.2.1的主能力。
- 19.1两个课时映射同一19.1；18.1.2.1/18.1.2.2可能是教辅拆课层，应逐一核对，不能当教材正式四级编号。
- 第14章 SAS/ASA/SSS/HL来源课时绑定14.2的相应教学范围，后台任务可细分；不能把所有14.2题都标作某一个全等模型。
- 第15章最短路径活动允许册次下独立节点，来源位于第15章也不强改树。
- 周末作业/月考/期中卷保留来源，逐题或逐小问附教材内容。Q2449应关联八上最短路径活动，坐标表示作为辅助；不能因出现“四边形”就主归21章。

课时题免重复手工“补知识点”是指**已核定绑定的教材范围可自动继承**，不是认为每道题核心能力都已人工确认。综合卷、错绑课时、内容明显冲突和多问混合仍进入异常队列。

### 5.3 后台少量特征：先表达事实，再谈模型

可重建 `problem_profile`：对象及关系、设问目标、变化量/常量、允许动作、表达载体、任务scope、提取证据位置和置信类别（明确/候选/未知）。例如 screenshot 源题：二维坐标；P/Q同在线段；PQ定长；周长最小；求达到最值的位置；模型候选“平移消定长+反射”。候选2240：静态平行四边形；已知长度和比；求点坐标。主要目标与约束直接不匹配。

模型别名如“将军饮马、造桥”只作搜索同义词；推荐依据显示约束和操作，不要求老师区分行业绰号。反射最短路、平移消定长、表面展开最短路必须不同；普通图形平移不能由“平移”一词提升为造桥模型。未知不等于否定，多解题允许多个可证实解法。

## 6. 公共算法优化

### 6.1 P0：低成本高收益，先控制假阳性

1. **字段隔离**：题目正文与设问、可核实图说明、选项、来源说明分开投影。来源/图像模板 alt 不参与语义配练；有数学含义的人工 alt 可作为独立弱证据。来源词可供全文搜索，但不能满足推荐 informative 门槛。跨页重复共用条件只在特征层归并，保留源HTML。
2. **分类型公式**：保留数字符号的精确指纹用于查重；代数 AST 操作结构用于代数配练；几何的线段数值赋值、点坐标、角度条件提取为事实，不能独立满足 structure 门槛。只有表示容器等价时才去掉冗余 mrow，保留分数、根号、上下标语义。字母实体须一致重命名，不允许把 x+x 与 x+y 都无差别 var 化。
3. **目标/条件门控**：先识别求最值、求位置、证全等、证平行/相等、求角、求长度、判形、作图等。纯几何推荐必须有目标兼容+至少一项关键关系/操作证据；仅共同章、背景、普通等式不得进入默认配练。最值与静态坐标计算冲突、表面展开与平面反射冲突优先阻断；不因为题面没写出某性质就认定矛盾。
4. **合并推荐和反查的证据规则**：共用 profile 和低信息结构过滤。反查允许更宽召回，但分成“有归位证据”和“仅检索命中，待核对”，后者不默认批量选取。父级仅筛范围/弱排序，不能单独产生补标建议。显式全文搜索仍可宽查，不能破坏用户找题能力。
5. **层级重新命名和隔离**：教师确认/证据支持的配练、部分任务相关、同教材浏览；text_fallback默认放“搜索参考”折叠区。没有足够证据显示“暂未找到可靠配练题”。不要补足12条，也不要把 BM25 分数写成正确概率。

先用能力兼容的规则过滤，再在同级候选中用来源无关的任务/关系特征、教材距离、代数操作相似度、BM25细排。不要立即拍脑袋重设一串权重为“最优”；保留现有代数分支作为基线，几何/混合题采用更保守的置信上限。无法确定题型的混合题不能落入宽松分支。

### 6.2 P1：结构抽取与多问覆盖

从 HTML/MathML 统一数学token，识别点、线段、直线、三角形/四边形，关系包括平行、垂直、中点、等长、角相等、点在边/延长线、折叠前后对应、定长动段；建立轻量关系图，规范实体名而保留同一对象复现。只对明确题面信息建边，未知图条件标 unknown。比较关键子图与目标，不要求整图同构，不根据图片看起来相似推断垂直/等长。

分离各问的目标和共用条件，建立最少的前问依赖；只匹配第2问时卡片明确提示，第1问结果必要时同时带出。小问身份来自稳定scope及内容版本，不从简单“(1)”正则硬认坐标或公式。现 original_scopes 只是编号抽取，不能宣称已有语义问次匹配。

图像：本地可先做资产去重、可用性检查、OCR字符候选与文字证据融合；像素相似只能召回。角标/垂直标识、遮挡、不同画法与比例失真限制决定了纯本地规则不能可靠覆盖全部几何。答案解析：当前只有49题有 answer_html且均未标已审核，不能作为全库主信号；经核验的解析可支持方法链，未审核解析只给候选。题干内已有解法材料（如506）与独立答案需分别标注来源，避免将解法泄露到学生题面。

### 6.3 P2：离线/入库 AI 辅助，不在每次点击时赌语义

按变更题增量产生“教材内容+目标+关系+可能解法+证据片段+未知项”的受限 JSON，提供题图和题面，必要时经审核答案；校验引用实体真实存在、选择范围合法、模型依赖满足、版本未过期。不把AI置信分当校准概率。教师无需逐题输入，只处理不确定/冲突和使用时顺手确认。

离线本地模型适合隐私与批处理，但有部署、资源和OCR能力成本；外部API更省本地部署，需用户单独选择数据出境和费用边界。此研究未发送任何题库内容到外部模型。AI推断不覆盖人工确认，低置信不参与自动“同方法”；向量召回只是召回，不能绕开目标与条件门控。

| 手段 | 投入 | 即时收益 | 准确率边界 |
|---|---|---|---|
|隔离来源噪声、伪公式、降低默认推荐资格|低至中|减少明显误推，改善可解释性|可能降低覆盖，不能补出图中事实|
|教材绑定、异常队列|中|显著减少重复标注、统一老师入口|绑定范围≠核心方法|
|目标/关系规则、多问依赖|中至高|覆盖常见全等/最短路/勾股/四边形|复杂构造和隐含条件仍未知|
|审核答案信号|中|可解释方法证据|当前样本稀缺且未审核|
|OCR/视觉/离线AI|高，另有维护成本|扩大复杂几何覆盖|必须校验并允许拒答；当前未测得精确率|

## 7. 补标和教师工作流

`TaxonomyWorkspace` 转成“教材内容与归位”：左侧版本与册次树，右侧显示来源课时绑定、待归位综合卷、冲突项。普通教师不看到强/弱方法、Domain等维护术语。目录编辑由维护入口管理，常用入口只需教材内容选择。

`ReverseLookup` 改为“找尚未归位的相关题”：已绑定明确课时先移出日常队列；综合卷允许多归属、按小问定位，默认显示证据充足项。用例题检索时展示“目标一致/关键关系支持/只有同背景/未知图条件”，并允许反例检索；保留现有 source_key+expected_revision、整批冲突回滚与不改变答案审核状态的保护。

推荐结果提供“能配练/仅某问/不相同/暂不判断”，理由用简短选项（目标不同、关键条件不同、只同背景等）+可选文字。先沉淀为题对反馈，带双方内容版本和范围；“不能配练”不自动删除题目标签，也不直接给所有同类题下结论。现错题评估还绑定学生错因，不能自动升级成所有学生通用的题对金标准。一般题库的反馈与错题个性化评估分开，教师主动确认后才复用。

批量建议必须显示来自哪种证据、受影响题数和可撤销批次。算法升级不得清除教师拒绝或正向确认；正文变化使旧确认待复核，单纯投影重建不应伪造正文修改。

## 8. 兼容迁移与分期

### 8.1 保护现有信息

新增字段/关联，不就地清空 knowledge/methods。不改变题目id/source_key、正文页、assets、答案、审核状态、来源目录。taxonomy原ID不能复用为教材node_id。保留“旧标签→教材节点/模型候选”的多对多映射，区分一对一确定映射、只可映射到范围、一对多待确认、无法映射；尤其T22不能整组映到八上15章，坐标标签也不能映到唯一章。

映射绑定变动应使用独立内容分类版本；实际人工修改题目时沿用现revision冲突保护。不要批量 bump 全部题目正文revision导致所有错题确认失效。新增算法版本/教材版本单独用于缓存过期，既不隐瞒语义变化，也不把全部变更当作题干变更。

课程导入导出需明确承载教材链接、教材版本引用以及必要的自定义节点定义。当前协议课程v3传知识方法字符串，不能假设多加字段旧导入器会接受；要先改 course_validation、course_merge、library_package 和类型/Schema，再决定能力扩展或升级版本。未知新字段不可静默丢失；面向旧客户端可显式导出兼容模式，附说明无法保留的新功能，不冒充无损。

历史快照保持冻结，不追改旧题篮导出内容；读取时可展示旧标签，并可额外标“当前教材映射”，不得覆盖快照内原文。错题与配练记录的source_key/revision/assessment/context语义继续保持。备份新增authority表必须同步 backup_validation严格表列、唯一键和restore；重建表只保留确定可重建数据。当前库 snapshots=0，不能以此宣称已验证历史兼容，需独立夹具。

### 8.2 分期交付建议

| 阶段 | 工作包 | 退出标准 | 估算，仅用于排期 |
|---|---|---|---|
|P0A|冻结小评测集、当前结果基线、来源噪声/低信息公式隔离、几何保守放行、统一反查过滤|明显反例不再自动配练；正例保留；代数回归无新增严重误推；允许拒绝推荐|约3–5工程日，不含老师评审等待|
|P0B|核定八上/八下教材树与课时映射草案、UI不再要求重复补“知识点”|明确绑定与综合卷异常可见；不动旧标签|约3–5工程日，可在算法工作后分批推进|
|P1|新authority/迁移、正常导入导出/备份兼容、目标关系图、多问覆盖、教师反馈|最小完整兼容矩阵通过，评测达到双方批准门槛|约1–3周，取决于支持模型和历史格式|
|P2|复杂图像/AI候选、扩展册次、基于审阅数据校准|有独立盲测与成本/隐私选择，未知题仍能拒绝|单独试点后估算，不承诺一次覆盖所有几何|

以上是研究后的粗估，未实现、未测性能，不能作为交付工期承诺。先完成P0A才能比较算法改进，目录工程不应掩盖推荐错误。

实施时同步编辑页、题库、错题入口的公共规则，避免三个入口给出不同语义。同步协议、规则说明和制作数据包Skill（至少 create-math-data-package；涉及课堂目录时同步相关课件Skill）。本次不修改这些文件。

## 9. 最小充分、可复现的验收设计

### 9.1 评测对象与金标准

先固定 **40 个独立源题**：代数12（整式/因式分解/分式/根式各3）；几何20（全等4、反射与造桥4、勾股折叠/格点/表面展开4、四边形4、坐标综合4）；综合卷/缺标8。来源分组与教学任务同时记录，避免把来源章当标签。当前库缺题的模型用真实教材题或可审阅人工变式补齐，作为单独数据域，不伪称已有库覆盖。特殊四边形21.3当前没有独立来源课时，虽别章可能含相关题，必须专门补足评测。

将同源变式、重印、同图改数放同一分组，开发调参24题、封存16题，不能按近重复随机拆分。每题保存内容哈希、图引用、目标、关键条件、允许解法、正确对应scope、必须拒绝的硬负例。老师先判断“同训练目标且关键步骤可迁移/部分对应/仅同教材内容/无关/信息不足”，不要先看算法理由。至少第二人复核分歧；本文的样例判断是研究诊断，不替代教师金标准。

当前真实锚点用于验收，绝不能用于代码条件：1↔1613（对应角正例）、1↔2276（部分能力而非整题）；501↔80（反射最值正例）；500–506（反射与平移同活动异方法）；502↔503（双边界最短路）；2100↔1989（高求边周长，需分类）；2100↔1301（硬负/方法不同）；2240↔2162（同平行四边形坐标但步骤差异，需标局部）、2240↔1188（复杂综合局部）；505↔352（明显负例）；T22.05反查中的2078/355（不同最短路/非最短路）。截图2449须待取得完整题面和原图后固定为单独fixture，不能引用不存在的开发库记录。

### 9.2 指标及建议门槛（均为待老师拍板的目标，非已达成）

- 主指标：默认“可配练”Precision@3，空返回不算正确；同时报告实际展示对数/有效源题数、覆盖率与有正例时Recall@3。最高层严重新增误推为0；几何已展示题对精确率目标≥90%，代数不低于同集旧基线。样本小必须列分子分母及逐对差异，不能用四舍五入掩盖一次错误。
- 几何有可靠正例的源题覆盖建议≥60%，否则可能靠全拒绝“提高精度”；证据不足集合则应高拒绝，不强行凑数。具体覆盖目标在金标准建立后按可抽取模型冻结。
- 单独统计：标签原样、仅topic、移除方法、移除全部标签四种条件；题目是否图依赖、是否多问、是否综合卷。不要把同一源题四种模式当成四个独立样本提高显著性。
- 反查独立统计Precision@10、正确未归位项Recall@20、每确认一题平均需检查候选数；不能把已经有目标标签的题留在分母，因为现代码会排除它们。
- 教师负担：固定两组相同规模任务，对比点击数、检查题数与用时；不能只报建议覆盖题数。

### 9.3 最少的回归与兼容矩阵

1. 正负例各覆盖目标冲突、关键条件冲突、同模型异名称、同背景异模型、多问局部、无图未知和无可靠候选。算法规则不得读取题号/文件名/课时alt作为配练证据。
2. 对6个代表源题做稳定身份重编号、点名一致重命名、来源改名/alt换模板、等价MathML分组重排。推荐资格与语义级别一致（同分排序允许ID顺序变化），正文和受管资产哈希不变；只改变关键条件/任务时结果应相应变化。
3. 代数至少检查共享变量与独立变量、分子分母、负号、指数、约分禁值与重印；几何至少检查点在线段/延长线、同侧/异侧、定长段方向、单反射/双反射/平移/展开；无法证明等价就不强行归一。
4. 在独立临时workspace用正常命令入口执行推荐/反查/批量归位，并验证题库、编辑页、错题三入口相同规则。未执行前不要把本文Python复算当作产品验收。
5. 一组旧课程包→新程序→导出→重导入；一组新包含多归属/自定义节点；旧备份无taxonomy、新备份有教材authority；旧快照冻结、旧错题评估过期逻辑；批量归位中一题revision冲突整批不写。对旧不支持客户端明确拒绝或显式降级。
6. 最小样本通过后，只在出现新失败、改动范围扩大、或新增模型时追加对应场景；不默认全库重新导出、重标、全量渲染。本文没有改排版，不需要WPS/PDF导出回归。

## 10. 需要用户和老师拍板的取舍

1. 是否采用B：教材目录作为唯一日常分类入口，后台保留旧标签与任务证据；是否允许综合题多教材关联和小问关联。
2. 默认“类题”是否只展示证据充分项、允许为空，把同节浏览放到主动展开区；用多少覆盖换取更少误推。
3. 学校实际使用的版次与八下所给文件的定稿差异；是否先上线核定八上/八下，其他册次保持草案。
4. 教师愿意投入多少小规模盲审时间；推荐确认要区分整题、部分和某学生错因，是否接受简短纠偏动作。
5. P2是否允许离线AI、本地硬件投入或外部API及成本；不是P0前置条件。

## 11. 本次自查与未完成边界

已核验简报指定核心源文件、相关前端与协议，当前词表数量和库统计、16源题两模式复算、三项独立SQL交叉检查、反馈两张截图、指定PDF204页/无文本层及目录、六章小结和21章部分正文。没有修改已有源码、配置、词表、测试、文档；没有调用任何 git checkout/restore/reset。仅新增本gitignored报告。

最终保护检查：`git status --porcelain=v1` 与开始基线逐行相同，共64行（62个既有修改文件、2个既有未追踪入口）。开发库SHA-256前后相同。附录脚本已检查可独立编译执行其初始化，不依赖临时模块。`qa/tmp_research` 的临时脚本、结果和7张渲染图已逐文件删除，空目录也已删除；原有 `qa/tmp_textbook_toc` 是输入资料，未改动或清理。没有在C盘创建研究临时文件。

尚未完成且不可冒充完成：Q2449的当前库/正常API重现、六册正式原书逐小节审校、整库人工准确率、任何新算法实装、真实教师金标准、AI/图像识别精度、端到端迁移。以上不阻碍提出方案，但分别是后续相应阶段的验收门槛。

## 附录A：只读复核查询

```sql
SELECT count(*),min(id),max(id) FROM questions;
SELECT id FROM questions WHERE id IN (2240,2449);
SELECT json_extract(payload,'$.chapter') chapter,count(*) n,
 sum(json_array_length(json_extract(payload,'$.knowledge'))>0) knowledge_nonempty,
 sum(json_array_length(json_extract(payload,'$.methods'))>0) methods_nonempty
FROM questions GROUP BY chapter;
SELECT json_extract(payload,'$.kind'),count(*) FROM taxonomy_terms GROUP BY 1;
SELECT * FROM workspace_meta;
SELECT id,json_extract(payload,'$.knowledge'),json_extract(payload,'$.methods'),
 json_extract(payload,'$.plain_text') FROM questions WHERE id BETWEEN 500 AND 506;
SELECT count(*) FROM question_knowledge k LEFT JOIN taxonomy_labels l
 ON l.facet='knowledge' AND l.label=k.value WHERE l.term_id IS NULL;
SELECT count(*) FROM question_postings a JOIN question_postings b USING(term)
 WHERE a.question_id=500 AND b.question_id=505;
SELECT count(DISTINCT a.skeleton) FROM question_formulas a
 JOIN question_formulas b USING(skeleton) WHERE a.question_id=2100 AND b.question_id=2228;
```

使用 sqlite mode=ro，并打开 query_only；不要用程序启动代替只读统计。常规全文搜索投影 `question_index.search_text` 含 notes 和标签，而推荐正文投影采用 pages/html，二者不是同一查询语义。

## 附录B：本次排名复算器

下列脚本只用于复核本文基线，读取既存投影，不调用产品代码。其 freq 的汉字范围适用于本次T22.05中文词名与别名，不声称完全实现Rust Unicode分词；排名本体直接读持久化词项而无此差异。保留标签和关闭标签的分数不表示正确概率。

```python
import sqlite3,json,pathlib,hashlib,collections,math,re
root=pathlib.Path('D:/Lab/1')
p=root/'dev-runtime/test-data/workspace/bank.sqlite3'
db=sqlite3.connect(p.as_uri()+'?mode=ro',uri=True)
db.execute('PRAGMA query_only=ON')
db.execute('BEGIN')
def rows(sql,args=()): return db.execute(sql,args).fetchall()
Q={i:json.loads(s) for i,s in rows('select id,payload from questions')}

D={i:(n,f) for i,n,f in rows('select * from question_documents')}
N=len(D); avg=sum(x[0] for x in D.values())/N
T={i:json.loads(s) for i,s in rows('select * from taxonomy_terms')}
tags=collections.defaultdict(set); tp=collections.defaultdict(set)
for i,t in rows('select distinct question_id,term_id from question_tags'): tags[i].add(t);tp[t].add(i)
W=collections.defaultdict(dict); WP=collections.defaultdict(dict)
for i,t,tf in rows('select * from question_postings'): W[i][t]=tf;WP[t][i]=tf
F=collections.defaultdict(lambda:collections.defaultdict(set)); FP=collections.defaultdict(lambda:collections.defaultdict(set))
for i,pos,s,f in rows('select * from question_formulas'): F[i][s].add(f);FP[s][i].add(f)
materials={i for i, in rows('select * from practice_materials')}
def idf(df):return math.log((N+1)/(df+.5))
def bm(w,tf,l):return w*tf*2.2/(tf+1.2*(.25+.75*l/max(1,avg)))
def informative(t):return len(t)>=2 and not t.isnumeric()
def rank(i,untag=False):
 e=collections.defaultdict(lambda:collections.defaultdict(float));mass=imass=iterms=0
 if not untag:
  for t in sorted(tags[i]):
   term=T[t];kind=term['kind'];weight=idf(len(tp[t]))
   for j in tp[t]:
    if kind=='subtopic':e[j]['sub']+=1;e[j]['specific']+=weight;e[j]['rare']=e[j]['rare'] or weight>=2
    elif kind=='topic':e[j]['topic']+=1
    elif kind=='method' and term['weight_tier']=='strong':e[j]['strong']+=1;e[j]['specific']+=weight
    elif kind=='method' and term['weight_tier']=='weak':e[j]['weak']+=1
 for t in sorted(W[i]):
  w=idf(len(WP[t]));mass+=w;inf=informative(t)
  if inf:imass+=w;iterms+=1
  for j,tf in WP[t].items():
   h=e[j];h['bm']+=bm(w,tf,D[j][0]);h['matched']+=w;h['terms']+=1
   if inf:h['iterms']+=1;h['imatch']+=w
 for s in sorted(F[i]):
  operands=s.count('t3:var')+s.count('t1:#')
  if operands==0 or operands==1 and s.replace('<4:mrow','').replace('>4:mrow','') in ('t3:var','t1:#'):continue
  w=idf(len(FP[s]))
  for j,fs in FP[s].items():
   h=e[j];h['repeated']+=len(fs&F[i][s]);h['shapes']+=1
   if operands>=2:h['bonus']+=w
   h['distinct']=h['distinct'] or operands>=3 and w>=2
 result=[]
 for j,h in e.items():
  cov=h['matched']/max(mass,1e-15);wc=h['imatch']/max(imass,1e-15)
  lex=h['terms']>=3 and h['iterms']>=2 and wc>=.22 and cov>=.22 and h['bm']/max(mass,1e-15)>=.18
  structure=h['distinct'] and (h['iterms']>=2 and wc>=.22 or iterms<=2 and h['bonus']>=3)
  tier=0 if h['sub'] and (h['strong'] or h['rare'] and (lex and cov>=.35 or structure)) else 1 if h['topic'] else 2 if lex or structure else None
  if tier is None or j==i or i in materials or j in materials or D[i][1] is not None and D[j][1]==D[i][1]:continue
  score=h['bm']+min(h['bonus'],12)+h['specific']*(1 if tier==0 else .5)+min(h['weak']*.1,.3)
  result.append((tier,-score,j,dict(h),cov,wc))
 seen=set(); out=[]
 for r in sorted(result):
  fp=D[r[2]][1]
  if fp is not None and fp in seen:continue
  seen.add(fp);out.append(r)
 return out
def freq(s):
 out=set()
 for part in re.findall('[\u3400-\u9fff]+|[A-Za-z0-9]+',s):
  if '\u3400'<=part[0]<='\u9fff':out.update([part] if len(part)==1 else [part[k:k+2] for k in range(len(part)-1)])
  else:out.add(part.casefold())
 return out
def reverse(t,examples):
 term=T[t];words=set().union(*(freq(w) for w in [term['name']]+term['aliases']))
 ew=set().union(*(set(W[i]) for i in examples))-words
 e=collections.defaultdict(lambda:collections.defaultdict(float))
 for w in words|ew:
  ps=WP[w]
  for i,tf in ps.items():
   score=bm(idf(len(ps)),tf,D[i][0])
   if w in words:e[i]['words']+=1;e[i]['score']+=score
   elif len(ps)<=max(N*.25,2):e[i]['examples']+=1;e[i]['score']+=.25*score
 shapes=set().union(*(set(F[i]) for i in examples))
 for i in D:
  count=len(set(F[i])&shapes)
  if count:e[i]['shapes']=count;e[i]['score']+=.8*min(count,4)
 if term['kind']=='subtopic':
  for i in tp[term['parent_id']]:e[i]['parent']=1;e[i]['score']+=.5
 hits=[(-h['score'],i,dict(h)) for i,h in e.items() if i not in tp[t]|materials|set(examples) and (h['parent'] or h['shapes'] or h['words'] or h['examples']>=2)]
 return sorted(hits)
if __name__=='__main__':
 for i in [1,120,300,500,501,502,503,504,505,506,700,1000,1900,2000,2100,2240]:
  if i not in Q:continue
  for untag in [False,True]:
   rr=rank(i,untag);print('\nQUERY',i,'untag',untag,'total',len(rr),Q[i]['plain_text'][:140],Q[i]['knowledge'])
   for tier,score,j,h,c,w in rr[:5]:print(j,['focused','topic','text'][tier],round(-score,2),Q[j]['plain_text'][:180],Q[j]['knowledge'])
 print('\nREVERSE')
 for t in T:
  if T[t]['name']=='利用轴对称求折线最短路径':
   for examples in [[],[500],[505]]:
    rr=reverse(t,examples);print(t,examples,len(rr));print([(i,round(-s,2),Q[i]['plain_text'][:130],h) for s,i,h in rr[:10]])

```
