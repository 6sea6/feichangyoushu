# 初中数学 LaTeX/TikZ 出版级矢量重绘规范（Standalone XeLaTeX）

请严格遵循本规范输出可直接经 `xelatex` 编译为单页 PDF、再由 `dvisvgm --pdf --no-fonts --exact-bbox` 转为纯路径 SVG 的**完整独立 `.tex` 文档**。严禁引用任何外部文件、`\input{...}`、外部位图或不存在的自定义宏包/宏命令。

## 1. 强制文档框架与真实字体绑定（严禁回退 Computer Modern）

必须使用 `\documentclass[tikz,border=4pt]{standalone}`，按下列顺序加载宏包并绑定真实 **Times New Roman**（数学字母、数字、常用运算符）与 **SimSun**（中文及教材几何符号 `≌` `∥`）；`latinmodern-math.otf` 必须写文件名（不要写系统显示名），且不要在 `unicode-math` 之后加载 `amssymb`：

```tex
\documentclass[tikz,border=4pt]{standalone}
\usepackage{amsmath}
\usepackage{fontspec}
\usepackage{xeCJK}
\usepackage{unicode-math}
\setmainfont{Times New Roman}
\setCJKmainfont{SimSun} % 灰底需更厚实中宋时可改用 STZhongsong，禁用 FakeBold/AutoFakeBold
\setmathfont{latinmodern-math.otf}
\setmathfont{Times New Roman}[range=up/{latin,Latin,num}]
\setmathfont{Times New Roman Italic}[range=it/{latin,Latin}->up]
\setmathfont{Times New Roman}[range={"002B,"002D,"003D,"0028,"0029,"005B,"005D,"002C,"002E,"003A,"003B,"002F,"003C,"003E,"00B0,"00B1,"00D7,"00F7,"2212,"2264,"2265,"2260,"2248}]
\setmathfont{SimSun}[range={"224C,"2225}]
\setmathrm{Times New Roman}
\usetikzlibrary{calc,intersections,positioning,arrows.meta,patterns,angles,quotes,decorations.markings}
```

- 仅加载实际用到的 TikZ 库；凡使用 `below left=1.5pt and 1.5pt` 等二维 `and` 偏移语法时，必须加载 `positioning`。
- 绘制函数图像时可加载 `\usepackage{pgfplots}` 与 `\pgfplotsset{compat=1.18}`，并按表达式与定义域精确绘图，禁止手绘贝塞尔曲线冒充函数图像。

## 2. 忠实原图、纠偏与几何构造约束

- **扫描纠偏与规范化**：参数化拉平水平/竖直边，保证坐标正交、网格等距、平行/垂直/对称关系严格成立、多联图顶底及图名基线齐平、对称直角标与尺寸线出头对称统一。
- **精确依赖点构造**：独立顶点可设合理坐标；中点、垂足、交点、对称点、旋转点、平行点、角平分线交点等依赖点必须通过 `calc` / `intersections` / 三角函数精确推导，禁止目测凑点。
- **真实尺规圆弧**：圆弧必须由真实圆心、半径与起止角绘出，禁止用自由曲线或折线仿冒尺规作图痕迹；保留原图全部作图弧与交点出头比例。
- **不擅自特殊化**：一般三角形、四边形等不得无故画成等边、等腰或直角；禁止添加原图没有的解题辅助线或装饰性顶点圆点（仅原图明确有实心点/圆心/定点/动点标记时才画圆点）。
- **错误选项保真**：选择题中错误选项须忠实保留原图错误构造，绝不可自行“修成”正确几何关系。
- **禁止非等比缩放**：全图保持 `x`、`y` 等比例（圆必须为真圆，禁止使用不等的 `xscale`/`yscale` 或倾斜变换）。

## 3. 线宽、颜色、阴影与填充

- **线型层级（纸面终态 0.70 pt / 课堂 HTML 2.42 px）**：统一 `line cap=round, line join=round`。导出引擎会按实际打印/展示尺寸将几何主轮廓等比校准至纸面 **0.70 pt**（课堂 **2.42 px**、桌面预览 **1.64 px**），源头起稿仍须按合理比例落线以保证标注间距与箭头比例准确：常规单图与选项图主线默认 **`1.15pt`**（推荐区间 **`0.95–1.30pt`**，可比选项组内成员取同一档位）；辅助线/虚线/尺规弧/角弧/直角标取主线 **`0.75×`**（默认 `0.85pt`）；尺寸线/箭杆/等长短杠取 **`0.70×`**（默认 `0.80pt`）；尺寸界线取 **`0.60×`**（默认 `0.70pt`）；浅网格取 **`0.375×`**（黑度 28%–40%）。
- **黑白与彩色分流**：
  - 黑白或灰影原图保持纯粹黑白教材风格，忽略扫描纸张偏色和水印，禁止擅自上色；
  - 彩色数学图（坐标、彩线、网格、面积、拼图、户型、勾股树等）必须用 `xcolor`（RGB 或 HTML）准确还原有意义的彩线、彩箭头、彩点与均匀平填，先填后描，禁止装饰渐变、3D 质感或纹理。
- **阴影还原**：原图有实心灰影（如 `fill=black!12` / `fill=black!15`）或 45° 斜线剖面（如 `pattern=north east lines`）必须忠实保留；阴影上的文字加白衬或清晰避让，不可压断线框与箭头。

## 4. 字号、中文与标注避让

- **字号双向红线（90%–100%）**：在等显示宽度下，图中所有拉丁字母、数字、完整分式、图号及中文标注的视觉高度必须达到原图的 **90%–100%**，既不能偏小显得单薄，也严禁超过原图 100%。
- **字号与画幅匹配**：常规单图宽 5–7 cm 可从 `14–16pt` 起算，多联宽图 10–14 cm 可从 `17–20pt` 起算；选项小图（画幅长边约 `110–160pt`）拉丁字母通常在 `12–17pt`、中文说明在 `10.5–13.5pt` 内按原图比例精准匹配。
- **标注清晰避让**：所有标签避开线段、圆弧、箭头与密集交点，不压线、不重叠；同底边或同排顶点标签（如 `B, D, C`）保持水平基线一致。
- **选项字母外置**：选择题选项图的外部编号 `A`/`B`/`C`/`D` 由课件 HTML 图注自动渲染，**禁止在选项 SVG 内额外绘制选项编号 `A.`/`B.`/`C.`/`D.`**（除非原图内部本身含有几何顶点字母如 $\triangle ABC$ 的顶点 `A`）。

## 5. 同组选项一致性（当提供组契约时）

- 组内所有选项必须使用同一档位的主线宽、辅线/作图弧线宽、拉丁字号与中文字号。
- 当策略为 `shared-geometry` 时，共同底图（如共同 $\triangle ABC$）须采用完全一致的顶点坐标，并优先用**单条闭合路径**（如 `\draw[mainline] (A)--(B)--(C)--cycle;`）绘出底图外轮廓，便于程序自动无损对齐。
- 当策略为 `shared-baseline` 时，共同基线（如水平公路 `l` 或共享底边）须位于完全一致的 `y` 坐标并采用完全一致的单位长度；宽跨度 `> 1.20` 的同尺度组保持各自紧凑画幅（不往窄图左右塞空白）。
- 当提供同组基准成员的参考 `.tex` 源码时，严格复用其坐标单位、样式宏与公共底图坐标，仅按当前原图差异替换本选项专属构造与标签，严禁照抄基准成员的选项特征。
