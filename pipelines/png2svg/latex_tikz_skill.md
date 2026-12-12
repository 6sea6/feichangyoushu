# 初中数学 LaTeX/TikZ 教材级矢量重绘 Skill 规范包

以下合并自本机已安装的 `create-math-lesson-plan` 与 `create-touch-math-courseware` 绘图 Skill 核心规范、模板及共享宏，请严格遵循其中的几何约束构造、线宽、阴影、标记、避让与忠实原图要求，输出可直接经 `xelatex` 编译为独立矢量 PDF/SVG 的完整 `.tex` 代码。

## 补充适配说明（本题库 PNG→SVG 试点）
- 原图如包含**实心或柔和灰色阴影面**（如 △BPC 阴影、三级台阶侧面浅灰阴影、正方形拼接阴影），必须用真实 TikZ 填充（如 `fill=black!15` / `fill=black!10` 等匹配原图明暗层次）忠实还原，切勿丢掉原图阴影。
- 原图如确实包含**中文文字标注**（如 `单位：dm`、`图①`、`图②`、`地砖A` 等），请使用 `\usepackage{xeCJK}` 并搭配 Windows 宋体 `SimSun`（回退 `Noto Serif CJK SC`），以便本机 `xelatex` 编译后经 `dvisvgm --no-fonts` 全部转曲为无外部字体依赖的纯矢量路径。
- **必须输出完整独立可编译的 `\documentclass[tikz,border=4pt]{standalone}` 文档**（不要假设外部 `_math-fonts.tex` 存在，也不要使用 `\input{...}`），并在导言区按以下顺序绑定真实 **Times New Roman** 数学数字/字母/常用运算符与 **SimSun** 中文及教材几何关系符 `≌`（全等）/`∥`（斜平行，因 Times New Roman 字库不含该字形，与项目 `fonts.rs` 保持一致；注意 `latinmodern-math.otf` 须按文件名加载，勿写系统显示名，且不要在 `unicode-math` 后再加载 `amssymb`）：
  ```tex
  \usepackage{amsmath}
  \usepackage{fontspec}
  \usepackage{xeCJK}
  \usepackage{unicode-math}
  \setmainfont{Times New Roman}
  \setCJKmainfont{SimSun} % 灰底中文需厚实中宋时可改用 STZhongsong
  \setmathfont{latinmodern-math.otf}
  \setmathfont{Times New Roman}[range=up/{latin,Latin,num}]
  \setmathfont{Times New Roman Italic}[range=it/{latin,Latin}->up]
  \setmathfont{Times New Roman}[range={"002B,"002D,"003D,"0028,"0029,"005B,"005D,"002C,"002E,"003A,"003B,"002F,"003C,"003E,"00B0,"00B1,"00D7,"00F7,"2212,"2264,"2265,"2260,"2248}]
  \setmathfont{SimSun}[range={"224C,"2225}]
  \setmathrm{Times New Roman}
  ```
- **字号比例上限**：图内全部数学字母、数字、分式、图号及中文标注在同显示宽度下的视觉字高须控制在原图 90%–100%，严禁超过原图 100%。
- **严格忠实原题图**：顶点字母、顺序、角度/直角/相等符号、虚线/实线、网格格数、坐标刻度、数值与单位、图形方位（左右/上下朝向）必须与原 PNG 和题干 100% 一致；原图没有的装饰点、多余辅助线或额外颜色一律禁止添加。

---
## 数学图形重绘规范（create-touch-math-courseware/references/math-drawing.md）

```markdown
# 数学图形重绘

仅在需要重绘时读取本文件。复用已安装 `create-math-lesson-plan` 的数学绘图资源：几何用 `references/tikz-geometry-style.md`，函数用 `references/tikz-function-style.md`；统一构造与样式在其 `assets/tikz-common.tex`。不引入教案、Word 锚点、教学摘要图或 Word 分页流程，不修改供方技能。

新绘图统一遵循[共享数学排版](../../create-math-lesson-plan/references/math-typography.md)，转为轮廓前核对实际字体；对照原题图重绘时，图内字母、数字、分式与中文标注的相对视觉字高控制在原图 90%–100%，严禁超过原图 100%。

默认绘图线宽为 **1.6pt**，包括横线；使用共享 `\TextbookLineWidth` 及主线、普通线、圆弧、辅助线、坐标轴和函数线样式。源文件不覆盖成其他默认线宽；用户明确另指定时，可在载入 `common.tex` 前定义 `\TextbookLineWidth`。重绘记录中的 `drawing.lineWidthsPt` 如有填写，应记录实际使用值。

## 构造和整组一致性

- 独立点可给坐标；垂足、中点、交点、对称点、旋转点等依赖点使用共享构造函数并写入 `geometry_construction`。圆弧使用真实圆心、半径及角度，不能用随手 Bézier 曲线模拟尺规痕迹。函数按表达式与定义域绘制。
- 同一命名顶点复用同一坐标，多个直角标记共用顶点时核对两组边与标记的连接；线段必须到达题意指定的边界或端点。原图没有顶点圆点时不额外添加。
- 原题证据决定构造。选择题“整组重绘”是对各独立选项统一引擎、样式、字号和线型，不是合图：A—D 分别输出素材、登记审批 ID 和实例 ID，分别缩放；禁止输出四选项拼图或把整张选项截图重复引用四次。选项字母由 HTML 显示，主体保留原有几何比例。错误选项保持原有构造，不自动修正为题目要求的正确关系。
- 局部修图和审批清单按入口及[对比审批](image-review.md)的整组一致性规则处理；破坏引擎/样式一致性时自动扩展，同组方法冲突才询问。
- 保留 TeX、紧凑绘图清单和编译报告。用 `drawing` 标明课件图形的重绘来源，例如 `{"engine":"tikz","style":"textbook-v1"}`。生成器检查同题图形选项没有混用重绘与原图、没有混用样式。
- 查看每图实际投屏尺寸和整组选项页面，检查几何关系、完整线段/圆弧、字母避让、裁剪和可读性。编译检查不能代替看图。
- 其他多图及单个选项内部多子图按[组合图判定](../../create-math-data-package/references/workflow.md#组合图保留与分组判定)决定拆分或保留，不因统一绘图样式而合并独立图。
- 构造时保持统一坐标单位，优先在 HTML 中等比调整成图尺寸。使用共享构造函数时，不直接套用未经验证的 TikZ `scale`；它可能使依赖点计算和显示坐标不一致。不可见辅助点不得撑大成图边界，边界仍需包含全部可见线段、圆弧和标签。

## 编译适配器

`scripts/compile_math.py` 自动查找同级教案技能，也可通过 `--provider` 指定其目录；依赖缺失时明确报告，不退回猜坐标或 AI 位图。通过供方 `math_support` API v1 调用共享编译，保留构造/函数验证器与 TikZ lint，输出路径化 SVG、PDF、PNG。它只适配数学绘图，没有伪造 Word 扫描记录。

```text
python <skill>/scripts/compile_math.py --manifest work/drawings.json --src-dir work/math/src --output work/math/rendered
```

绘图清单为 `{"figures":[...]}`。每条记录含 `stem`、`figure_kind`（geometry/function-plot）、`content`、`constraints`、`polygon_vertices`、`special_points`、`vertex_markers`，以及供方定义的 `geometry_construction` 或 `function_plot`。几何最小构造为 `{"independent_points":["A","B","C"],"derived_points":[],"relations":[],"source_basis":[]}`。依赖点的 operation/arguments 按供方几何参考编写；只阅读本次需要的类型参考，不反复加载完整教案技能。

每条记录可加 `group` 与 `option` 标识同题选项，另保留原题文件/页码等来源字段。源文件名与 `stem` 一致，使用有边界的 standalone 模板并 `\input{common.tex}`。公共资源由适配器暂存，字体转路径，禁止非等比缩放。工具通过 PATH 或 `--tex-bin` 发现，字体可用 `--font-dir` 指定。

有特殊几何条件时显式设置 `generality`（按供方约定，如 `special-by-constraint`），不要沿用一般位置默认值。需要数值复核的图可提供 `expected_points`，形如 `{"A":[1.5,2.4]}`（单位 cm）；TeX 同时将实际构造坐标写入日志，格式为 `GEOMETRY-A:42.67911pt,68.28658pt`。适配器比较预期与实际坐标，缺失或超出容差即停止；预期值必须由独立计算得到，不能照抄渲染日志。

## 编译与缓存

统一采用 XeLaTeX → PDF → PyMuPDF 路径 SVG，并生成 PNG。依赖发现、真实字体指纹、分层缓存、坐标证据和中断恢复以[共享编译](../../create-math-lesson-plan/references/math-compilation.md)为准。数学和 lint 检查不能被缓存跳过；视觉记录仅在来源、图形和显示尺寸均未变化时复用。
```

---
## 几何 TikZ 规范（create-math-lesson-plan/references/tikz-geometry-style.md）

```markdown
# Constraint-based TikZ geometry

## 执行提示

- **输入：** 几何题意及 manifest 构造关系
- **当前操作：** 构造、编译并检查最终尺寸图像
- **完成条件：** 几何约束、标记和标签正确清晰
- **修复范围：** 只重编译与复核改变的图

This reference covers geometry construction and geometry-specific visual judgment. Exact styles, line widths, point size, arc normalization, tick geometry, and the congruence outline are defined only in `assets/tikz-common.tex`.

## Construction contract

Rule @GEO.CONSTRAINTS: Express independent quantities, derived relations, invariants, required marks and label placement in the manifest/source. No separate five-part table is needed. Calculate dependent mathematical objects from named coordinates.

Rule @GEO.NAMED.COORDINATES: Use named coordinates. Raw pairs are allowed only for independent starting data; drawing commands and dependent objects use names or shared helpers.

Rule @GEO.CONSTRUCTION.PROOF: Manifest v5 is the executable construction proof. Partition every declared point into `independent_points` or one topologically ordered `derived_points` operation, record machine-provable relations, and bind at most one exact textbook label in `source_basis`. Every derived point must use the matching shared constructor in the TikZ source and must not also receive a raw coordinate. A transformation or incidence claimed only by prose, comments, equal-looking marks, or independently chosen coordinates is invalid.

Rule @GEO.GENERALITY: A generic object must not imply an unstated property. Use visibly unequal free lengths and noncanonical angles when relevant. Inspect the actual final-size figure; do not duplicate this judgment in a separate source comment ledger.

Rule @GEO.POINT.MARKERS: Ordinary polygon vertices and ordinary intersections have labels but no filled dots. Use the shared special-point style only when a declared non-vertex marker carries mathematical meaning, such as a center, fixed/moving point, construction point, or measured location.

## Derived constructions

Use the Manifest-bound shared constructors:

```tex
\TextbookReflectPoint{D}{A}{B}{C}
\TextbookRotatePoint{R}{A}{O}{60}
\TextbookTranslatePoint{Q}{P}{A}{B}
\TextbookMidpoint{M}{A}{B}
\TextbookRatioPoint{T}{A}{B}{2}{1}
\TextbookPerpendicularFoot{H}{P}{A}{B}
\TextbookIntersectionPoint{E}{A}{C}{B}{D}
```

For a right-angle mark, first derive the perpendicular relation, then place the mark at the actual middle vertex. Construct rectangles/rhombi from vectors or diagonals and derive side midpoints; never place related vertices independently.

## Marks, arcs, and circles

Rule @GEO.LABELS.MARKS: Every visible equality tick, right-angle box, angle arc, auxiliary line, or emphasized segment must correspond to a recorded true relation. Apply the same tick count only to proven equal segments. Labels stay clear of lines, marks, and dense intersections, normally about 3–5 mm from their points.

Rule @GEO.CIRCLE: Draw a mathematical circle with one center and one radius under equal x/y scale. Derive on-circle points from that radius. Never substitute an ellipse or apply nonuniform scaling. A compass hinge is one declared meaningful point unless a ring is itself mathematical data.

Rule @GEO.ARC: Record start angle, end angle, intended direction, normalized span, and any required through-angle. Use the shared minor/major/through helpers; reject coincident endpoints, a full revolution, or a minor/major classification with the wrong span.

```tex
\DrawSegmentTicks{normline}{A}{B}{1}
\DrawMinorArc{mainline}{O}{\r}{35}{145}
\DrawMajorArc{mainline}{O}{\r}{35}{145}
\DrawArcThrough{mainline}{O}{\r}{180}{0}{60}
```

Rule @GEO.CONGRUENCE: Use only the shared SimSun-outline congruence pic. It must remain path-based with the prescribed wave orientation and two horizontal bars; never replace it with a live Unicode or TeX font glyph.

```tex
\pic at (0,0) {simsun congruence};
```

## Textbook appearance

Rule @GEO.STYLE: Use the shared black textbook styles, dashed auxiliary construction, modest emphasis, rounded joins/caps, balanced whitespace, and no color, gradients, shadows, texture, decorative frame, or perspective effect.

Rule @GEO.LAYOUT: Keep triangles and composite panels readable rather than flat or cramped. Put labels outside dense intersections and away from circumferences; place radius labels near the radius midpoint. Use a single row of panels only while every label and mark remains legible at the manifest width.

Rule @GEO.SOURCE.FIDELITY: Apply @FIGURE.SOURCE.FIDELITY. A structure-only redraw may improve free generic choices; geometry-exact is reserved for positions or measures that are data.

## Source checklist

Before compilation, confirm the manifest construction proof, truthful marks, circle/arc definitions, label avoidance, marker policy, general-position audit, bounded standalone page, no CJK TikZ nodes, and no nonuniform scaling. The registered geometry lint policy rejects missing/mismatched constructors and raw reassignment of derived points.

## Compile and inspect

Only mathematical figures need the TeX toolchain. Run preflight when such figures are selected. Compile changed sources with the manifest and inspect the final-size output; reuse passing unchanged figures.

```text
python scripts/manage_workspace.py preflight --work-dir <work-dir>
python scripts/compile_tikz.py --src-dir <work-dir>/figures/src --manifest <work-dir>/manifest.json --svg-dir <work-dir>/figures/svg --pdf-dir <work-dir>/figures/pdf --png-dir <work-dir>/figures/png --report <work-dir>/figures/compile-report.json --jobs 2 --timeout-seconds 180
```

For registered final-size preview initialization and marking, read the checks-and-delivery reference. Template and common-style resources remain the existing assets; the compiler stages common.tex.

The shared compiler owns worker limits, checkpoints, dependencies and cache invalidation; see the compilation reference. Package installation remains an explicit setup action.

For compiler dependencies, font discovery, API and cache behavior, read [shared compilation](math-compilation.md).
```

---
## 函数 TikZ 规范（create-math-lesson-plan/references/tikz-function-style.md）

```markdown
# Pgfplots function figures

## 执行提示

- **输入：** 函数表达式、范围和 manifest
- **当前操作：** 绘制并检查函数图像
- **完成条件：** 定义域、特征点和图示正确清晰
- **修复范围：** 只修正受影响函数图

This reference covers constructing and visually judging Cartesian function figures. Manifest fields and expression validation come from Python contracts; axis and curve constants come from `assets/tikz-common.tex`.

Rule @FUNC.CONSTRAINTS: Use the registered `function-plot` kind and `assets/function-figure-template.tex`. Repeat the validated manifest ranges, curve expressions, domains, samples, styles, excluded values, features, and marked points exactly in standardized macros. Never hand-fit a curve with geometry segments, Bezier controls, or guessed coordinates.

Rule @FUNC.AXIS.SCALE: Choose a visible range and tick interval that contain all instructional features without shrinking the curve into unreadability. Use equal units only when equal geometric scale is pedagogically necessary; otherwise declare the scale intentionally.

Rule @FUNC.AXIS.ENDPOINT: Treat declared minima/maxima as outer labeled/data values. Keep the shared endpoint padding so the x-axis extends left/right of outer ticks and the y-axis extends below/above outer ticks, with arrowheads beyond the largest labels.

Rule @FUNC.AXIS.ORIENTATION: X-axis ticks point upward and their numbers sit below. Y-axis ticks point rightward and their numbers sit left. Keep axis letters and the origin label collision-free.

Rule @FUNC.CURVE.FEATURES: Derive zeros, vertices, symmetry axes, intersections, and other features from exact expressions. A declared vertex lies on a curve and is a verified local extremum; a symmetry axis passes mirrored-value checks.

Rule @FUNC.DOMAIN.ENDPOINTS: Keep every curve domain inside the declared range and split it at excluded values. Inverse-proportion branches never cross the excluded axis. Piecewise endpoints use truthful open/closed markers; ordinary clipping must not look like a defined endpoint.

Rule @FUNC.POINTS: Every marked point lies on a declared curve and uses its declared marker, purpose, label, and avoidance direction. Open/closed markers remain distinguishable in print.

Rule @FUNC.LABELS: Keep function, point, axis, and feature labels clear of curves, axes, guides, and arrowheads. TikZ nodes contain short mathematical tokens only; Chinese explanation belongs in Word or alternative text.

## Point plotting

Rule @FUNC.PLOTTING.POINTS: When the task says 描点 or supplies a point table, declare every supplied coordinate and at least three distinct closed `purpose=plotting` points. Draw them with the standardized plotting-point macro, not an ordinary closed-point macro.

Rule @FUNC.PLOTTING.GUIDES: Every plotting point retains dashed horizontal and vertical projections from the point to the axes. Guides stop at their axes and remain subordinate to the curve and point.

Rule @FUNC.PLOTTING.AXIS_VALUES: Show the matching nonzero x and y values at every guide endpoint, including off-tick values such as decimals. Use `O` at the origin. Reject missing, duplicated, or obscured values.

## Source pattern

```tex
\documentclass[tikz,border=5pt]{standalone}
\def\TextbookFunctionPlotEnabled{1}
\input{common.tex}
\begin{document}
\begin{tikzpicture}
  \begin{TextbookAxis}{-3}{3}{-1}{7}{1}{1}{none}{declared}
    \TextbookOrigin
    \TextbookPlot{f}{-3}{3}{160}{x^2}
    \TextbookPlottingPoint{-2}{4}
    \TextbookPlottingPoint{1}{1}
    \TextbookPlottingPoint{2}{4}
  \end{TextbookAxis}
\end{tikzpicture}
\end{document}
```

Use the standardized auxiliary-curve, open/closed point, labeled-point, asymptote, and symmetry macros that correspond to the validated manifest. Raw `addplot`, raw TikZ plot paths, CJK nodes, and italic digit overrides are lint failures.

Rule @FUNC.STYLE: Use black curves and axes, restrained optional major grid lines, no decorative color/fill/legend, genuine Times New Roman letters and numerals under [shared typography](math-typography.md). Apply @LAYOUT.MATH.NUMERAL to coefficients, exponents, ticks, and annotations.

Inspect the SVG at intended Word size, then its rendered page. Numerical validation and compilation never replace visual judgment.

## Compile and inspect

Only mathematical figures need the TeX toolchain. Run preflight when such figures are selected. Compile changed sources with the manifest and inspect the final-size output; reuse passing unchanged figures.

```text
python scripts/manage_workspace.py preflight --work-dir <work-dir>
python scripts/compile_tikz.py --src-dir <work-dir>/figures/src --manifest <work-dir>/manifest.json --svg-dir <work-dir>/figures/svg --pdf-dir <work-dir>/figures/pdf --png-dir <work-dir>/figures/png --report <work-dir>/figures/compile-report.json --jobs 2 --timeout-seconds 180
```

For registered final-size preview initialization and marking, read the checks-and-delivery reference. Template and common-style resources remain the existing assets; the compiler stages common.tex.

Compilation uses at most two independent workers by default, checkpoints each successful figure, and hashes actual TeX recorder dependencies and tools. A changed DPI rerasterizes only the PNG; source/common/tool/input changes invalidate vectors. Missing packages are reported together; installing them is an explicit setup action, never an automatic test action.

Function validation requires SymPy and proves the real domain, interior local extrema and asymptotic limits from the allowed arithmetic expression grammar, retaining cancelled denominator restrictions. MANIFEST.FUNCTION.REVIEW_REQUIRED means a symbolic result is unresolved, not passed; preserve the expression and resolve the unsupported claim before proceeding. Numerical samples and visual checks remain supplementary.

For compiler dependencies, font discovery, API and cache behavior, read [shared compilation](math-compilation.md).
```

---
## 几何图模板（create-math-lesson-plan/assets/figure-template.tex）

```tex
\documentclass[tikz,border=5pt]{standalone}
\input{common.tex}

\begin{document}
\begin{tikzpicture}
  % generality-audit: replace with the manifest's checked forbidden appearances
  % Independent layout choices.
  \def\r{2.0}
  \coordinate (O) at (0,0);

  % Derived geometry.
  \coordinate (A) at ($(O)+(35:\r)$);
  \coordinate (B) at ($(O)+(145:\r)$);

  % Main construction.
  \draw[circleline] (O) circle[radius=\r];
  \draw[normline] (A)--(O)--(B);

  % Ordinary endpoints A and B: labels only, no decorative vertex dots.
  \node[above right] at (A) {$A$};
  \node[above left] at (B) {$B$};

  % O is a mathematically meaningful center, so a marker is justified.
  \node[specialpoint] at (O) {};
  \node[below] at (O) {$O$};

  % For the Chinese textbook congruence sign, use:
  % \pic at (0,-2.8) {simsun congruence};
\end{tikzpicture}
\end{document}
```

---
## 函数图模板（create-math-lesson-plan/assets/function-figure-template.tex）

```tex
\documentclass[tikz,border=5pt]{standalone}
\def\TextbookFunctionPlotEnabled{1}
\input{common.tex}

\begin{document}
\begin{tikzpicture}
  % Keep this declaration synchronized with manifest.function_plot.
  \begin{TextbookAxis}{-5}{5}{-5}{8}{1}{1}{none}{declared}
    \TextbookOrigin
    % ID, domain start, domain end, samples, expression.
    \TextbookPlot{f}{-3}{5}{160}{x^2-2*x-3}
    \TextbookAxisOfSymmetry{1}{-5}{8}
    \TextbookClosedPointLabel{1}{-4}{V}{below right}
  \end{TextbookAxis}
\end{tikzpicture}
\end{document}
```

---
## 共享样式与构造函数（create-math-lesson-plan/assets/tikz-common.tex）

```tex
% Shared black-and-white middle-school textbook drawing styles.
% Actual Times New Roman faces selected by the shared compiler.
\input{_math-fonts.tex}
\usepackage{tikz}
\usetikzlibrary{calc,intersections,arrows.meta,angles,quotes,decorations.markings,svg.path}

% Function figures opt in before loading common.tex:
%   \def\TextbookFunctionPlotEnabled{1}
% Geometry-only figures therefore do not require pgfplots.
\ifdefined\TextbookFunctionPlotEnabled
  \usepackage{pgfplots}
  \pgfplotsset{compat=1.18}
\fi

% Shared courseware/lesson default; an explicit user width may override it.
\providecommand{\TextbookLineWidth}{1.6pt}
\tikzset{
  every picture/.style={line cap=round,line join=round,line width=\TextbookLineWidth},
  circleline/.style={draw=black,line width=\TextbookLineWidth},
  mainline/.style={draw=black,line width=\TextbookLineWidth},
  normline/.style={draw=black,line width=\TextbookLineWidth},
  auxline/.style={draw=black,line width=\TextbookLineWidth,dashed},
  % Ordinary polygon vertices are intersections/endpoints and receive labels
  % only. Use these explicit styles only when a point marker has meaning.
  specialpoint/.style={circle,fill=black,draw=black,inner sep=1.35pt},
  single tick/.style={
    postaction={decorate},
    decoration={markings,mark=at position 0.5 with {
      \draw[line width=0.65pt] (0,-2.8pt)--(0,2.8pt);
    }}
  },
  double tick/.style={
    postaction={decorate},
    decoration={markings,mark=at position 0.5 with {
      \draw[line width=0.65pt] (-1.7pt,-2.8pt)--(-1.7pt,2.8pt);
      \draw[line width=0.65pt] ( 1.7pt,-2.8pt)--( 1.7pt,2.8pt);
    }}
  },
  triple tick/.style={
    postaction={decorate},
    decoration={markings,mark=at position 0.5 with {
      \draw[line width=0.65pt] (-2.5pt,-2.8pt)--(-2.5pt,2.8pt);
      \draw[line width=0.65pt] ( 0.0pt,-2.8pt)--( 0.0pt,2.8pt);
      \draw[line width=0.65pt] ( 2.5pt,-2.8pt)--( 2.5pt,2.8pt);
    }}
  },
  % Exact SimSun U+224C outline, centered at the pic origin.  Use this instead
  % of live Unicode or \cong so the wave direction cannot be substituted.
  pics/simsun congruence/.style={
    code={
      \begin{scope}[yscale=-1]
        \begin{scope}[shift={(-7.47198pt,4.96186pt)},x=1pt,y=1pt]
          \path[fill=black,draw=none] svg {
          M1.69287-1.225872H13.192715V-.642123H1.69287V-1.225872
          M4.319738-9.2816V-8.697852
          Q3.560866-8.697852 2.977117-8.230853
          T2.393369-7.063356
          T2.977117-5.895859
          T4.436488-5.428861
          T6.012609-6.070984
          Q6.771482-6.713107 7.238481-7.413605
          T8.405978-8.639477
          Q9.164851-9.223225 10.390722-9.223225
          Q11.616594-9.2816 12.433842-8.639477
          T13.192715-7.004981
          Q13.192715-6.070984 12.375467-5.428861
          Q11.558219-4.845112 10.565847-4.845112
          V-5.428861
          Q11.20797-5.428861 11.791719-5.837484
          Q12.433842-6.304483 12.492217-7.004981
          Q12.608966-7.705479 11.908468-8.172478
          Q11.266345-8.697852 10.215598-8.639477
          T8.464352-7.880604
          Q7.822229-7.180106 7.35523-6.537983
          Q6.829857-5.837484 6.129359-5.312111
          Q5.428861-4.845112 4.261364-4.845112
          Q3.152242-4.845112 2.393369-5.487235
          Q1.69287-6.129359 1.69287-7.063356
          T2.451743-8.639477
          T4.319738-9.2816
          M1.751245-3.794365H13.25109V-3.210616H1.751245V-3.794365Z
          };
        \end{scope}
      \end{scope}
    }
  }
}

% Constraint-preserving point constructors.  Derived points in Manifest v5
% must be created by these commands, never by unrelated raw coordinates.
% Arguments are deliberately ordered to match geometry_construction records.
\newcommand{\TextbookReflectPoint}[4]{%
  \coordinate (TextbookReflectionFoot) at ($(#3)!(#2)!(#4)$);%
  \coordinate (#1) at ($(#2)!2!(TextbookReflectionFoot)$);%
}
\newcommand{\TextbookRotatePoint}[4]{%
  \coordinate (#1) at ([rotate around={#4:(#3)}]#2);%
}
\newcommand{\TextbookTranslatePoint}[4]{%
  \coordinate (#1) at ($(#2)+(#4)-(#3)$);%
}
\newcommand{\TextbookMidpoint}[3]{%
  \coordinate (#1) at ($(#2)!0.5!(#3)$);%
}
% #4:#5 are endpoint weights; the point is
% (#4*A + #5*B)/(#4+#5), so opposite weights are invalid.
\newcommand{\TextbookRatioPoint}[5]{%
  \pgfmathsetmacro{\TextbookRatioFactor}{(#5)/((#4)+(#5))}%
  \coordinate (#1) at ($(#2)!\TextbookRatioFactor!(#3)$);%
}
\newcommand{\TextbookPerpendicularFoot}[4]{%
  \coordinate (#1) at ($(#3)!(#2)!(#4)$);%
}
\newcommand{\TextbookIntersectionPoint}[5]{%
  \path[name path=TextbookIntersectionLineA] (#2)--(#3);%
  \path[name path=TextbookIntersectionLineB] (#4)--(#5);%
  \path[name intersections={of=TextbookIntersectionLineA and TextbookIntersectionLineB,by=#1}];%
}

\ifdefined\TextbookFunctionPlotEnabled
\pgfplotsset{
  textbook axis/.style={
    axis lines=middle,
    axis line style={-{Stealth[length=2.1mm]},line width=\TextbookLineWidth,black},
    xlabel={$x$},ylabel={$y$},
    xlabel style={at={(ticklabel* cs:1)},anchor=north west,font=\small},
    ylabel style={at={(ticklabel* cs:1)},anchor=south east,font=\small},
    tick style={black,line width=0.55pt},
    % With middle axes, inside means x ticks point upward and y ticks point
    % rightward.  The default labels remain below x and left of y.
    tick align=inside,
    tick label style={font=\small,/pgf/number format/1000 sep={}},
    scaled ticks=false,
    clip=true,
    clip mode=individual,
    axis on top=true,
    every axis plot/.append style={line cap=round,line join=round},
  },
  textbook grid none/.style={grid=none},
  textbook grid major/.style={
    grid=major,
    major grid style={draw=black!28,line width=0.35pt},
  },
  textbook aspect declared/.style={},
  textbook aspect equal-units/.style={axis equal image},
  functionline/.style={draw=black,line width=\TextbookLineWidth,no marks,smooth},
  functionaux/.style={draw=black,line width=\TextbookLineWidth,no marks,smooth},
}
\tikzset{
  textbook x coordinate value/.style={
    anchor=north,font=\scriptsize,inner sep=1.0pt,outer sep=0pt,
    yshift=-1.6pt,fill=white,
  },
  textbook y coordinate value/.style={
    anchor=east,font=\scriptsize,inner sep=1.0pt,outer sep=0pt,
    xshift=-1.6pt,fill=white,
  },
}

% Eight arguments: xmin, xmax, ymin, ymax, x tick distance, y tick distance,
% grid policy (none/major), and aspect policy (declared/equal-units).
% The declared limits define the outer labeled-tick/data range.  A fixed
% fraction of one tick is added on every side so the axis line extends past
% its first/last tick instead of ending in the tick or arrowhead.
\newenvironment{TextbookAxis}[8]{%
  \def\TextbookXAxisTickDistance{#5}%
  \def\TextbookYAxisTickDistance{#6}%
  \pgfmathsetmacro{\TextbookVisibleXMin}{(#1)-0.4*(#5)}%
  \pgfmathsetmacro{\TextbookVisibleXMax}{(#2)+0.4*(#5)}%
  \pgfmathsetmacro{\TextbookVisibleYMin}{(#3)-0.4*(#6)}%
  \pgfmathsetmacro{\TextbookVisibleYMax}{(#4)+0.4*(#6)}%
  \begin{axis}[
    textbook axis,
    textbook grid #7,
    textbook aspect #8,
    xmin=\TextbookVisibleXMin,xmax=\TextbookVisibleXMax,
    ymin=\TextbookVisibleYMin,ymax=\TextbookVisibleYMax,
    xtick distance=#5,ytick distance=#6,
  ]%
}{%
  \end{axis}%
}

% Curve ID is retained in the source for manifest-aware lint.  The remaining
% arguments are domain start, domain end, sample count, and the pgf expression.
\newcommand{\TextbookPlot}[5]{%
  \addplot[functionline,domain=#2:#3,samples=#4] {#5};%
}
\newcommand{\TextbookPlotAux}[5]{%
  \addplot[functionaux,domain=#2:#3,samples=#4] {#5};%
}
\newcommand{\TextbookClosedPoint}[2]{%
  \addplot[only marks,mark=*,mark size=1.55pt,draw=black,fill=black]
    coordinates {(#1,#2)};%
}
\newcommand{\TextbookOpenPoint}[2]{%
  \addplot[only marks,mark=o,mark size=1.75pt,line width=0.65pt,draw=black,fill=white]
    coordinates {(#1,#2)};%
}
% A plotting-method point retains both coordinate projections and the two
% corresponding axis values.  Bind guides, values, and point in one command
% so a weak model cannot omit any part of the construction trace.  Zero is
% represented by the separate textbook origin O to avoid a collision there.
\newcommand{\TextbookPlottingGuides}[2]{%
  \draw[auxline] (axis cs:#1,0)--(axis cs:#1,#2);%
  \draw[auxline] (axis cs:0,#2)--(axis cs:#1,#2);%
}
\newcommand{\TextbookPlottingAxisValues}[2]{%
  \begingroup
  \pgfmathtruncatemacro{\TextbookPlottingNonzeroX}{abs(#1)>0.000001 ? 1 : 0}%
  \pgfmathtruncatemacro{\TextbookPlottingNonzeroY}{abs(#2)>0.000001 ? 1 : 0}%
  \pgfmathtruncatemacro{\TextbookPlottingXNeedsLabel}{%
    abs((#1)/\TextbookXAxisTickDistance-round((#1)/\TextbookXAxisTickDistance))>0.000001 ? 1 : 0}%
  \pgfmathtruncatemacro{\TextbookPlottingYNeedsLabel}{%
    abs((#2)/\TextbookYAxisTickDistance-round((#2)/\TextbookYAxisTickDistance))>0.000001 ? 1 : 0}%
  \ifnum\TextbookPlottingNonzeroX=1
  \ifnum\TextbookPlottingXNeedsLabel=1
    \node[textbook x coordinate value] at (axis cs:#1,0)
      {$\pgfmathprintnumber{#1}$};%
  \fi
  \fi
  \ifnum\TextbookPlottingNonzeroY=1
  \ifnum\TextbookPlottingYNeedsLabel=1
    \node[textbook y coordinate value] at (axis cs:0,#2)
      {$\pgfmathprintnumber{#2}$};%
  \fi
  \fi
  \endgroup
}
\newcommand{\TextbookPlottingPoint}[2]{%
  \TextbookPlottingGuides{#1}{#2}%
  \TextbookPlottingAxisValues{#1}{#2}%
  \TextbookClosedPoint{#1}{#2}%
}
% Labeled point commands bind the marker, label, and avoidance direction in
% one operation so a declared label cannot silently disappear.  The fourth
% argument is a TikZ anchor direction such as above right or below left.
\newcommand{\TextbookClosedPointLabel}[4]{%
  \TextbookClosedPoint{#1}{#2}%
  \node[#4,font=\small,inner sep=2.5pt] at (axis cs:#1,#2) {$#3$};%
}
\newcommand{\TextbookOpenPointLabel}[4]{%
  \TextbookOpenPoint{#1}{#2}%
  \node[#4,font=\small,inner sep=2.5pt] at (axis cs:#1,#2) {$#3$};%
}
\newcommand{\TextbookPlottingPointLabel}[4]{%
  \TextbookPlottingPoint{#1}{#2}%
  \node[#4,font=\small,inner sep=2.5pt] at (axis cs:#1,#2) {$#3$};%
}
\newcommand{\TextbookVerticalAsymptote}[3]{%
  \draw[auxline] (axis cs:#1,#2)--(axis cs:#1,#3);%
}
\newcommand{\TextbookHorizontalAsymptote}[3]{%
  \draw[auxline] (axis cs:#2,#1)--(axis cs:#3,#1);%
}
\newcommand{\TextbookAxisOfSymmetry}[3]{%
  \draw[auxline] (axis cs:#1,#2)--(axis cs:#1,#3);%
}
\newcommand{\TextbookOrigin}{%
  \node[below left,font=\small,inner sep=1.5pt] at (axis cs:0,0) {$O$};%
}
\fi

% Draw a segment and its equality mark in one operation.  Do not apply tick
% styles to a bare \path: weak/old TeX toolchains may omit the postaction.
% Usage: \DrawSegmentTicks{normline}{A}{B}{1}
\newcommand{\DrawSegmentTicks}[4]{%
  \ifcase#4\relax
    \PackageError{tikz-common}{Tick count must be 1, 2, or 3}{}%
  \or \draw[#1,single tick] (#2)--(#3);%
  \or \draw[#1,double tick] (#2)--(#3);%
  \or \draw[#1,triple tick] (#2)--(#3);%
  \else
    \PackageError{tikz-common}{Tick count must be 1, 2, or 3}{}%
  \fi
}

% Constraint helpers.  The first argument is the name of the derived point.
\newcommand{\TikZMidpoint}[3]{\coordinate (#1) at ($(#2)!0.5!(#3)$);}
\newcommand{\TikZPerpendicularFoot}[4]{\coordinate (#1) at ($(#3)!(#2)!(#4)$);}
\newcommand{\DrawCircleThrough}[3]{%
  \draw[#1] let \p1=($(#3)-(#2)$),\n1={veclen(\x1,\y1)} in
    (#2) circle[radius=\n1];%
}

% Arc helpers use a normalized signed delta and reject coincident endpoints.
% Usage: \DrawMinorArc{mainline}{O}{\r}{180}{60}
\newcommand{\DrawMinorArc}[5]{%
  \begingroup
  \pgfmathsetmacro{\TikZArcDelta}{mod((#5)-(#4)+540,360)-180}%
  \pgfmathtruncatemacro{\TikZArcValid}{abs(\TikZArcDelta)>0.0001 ? 1 : 0}%
  \ifnum\TikZArcValid=0
    \PackageError{tikz-common}{Minor arc endpoints must be distinct}{}%
  \else
    \draw[#1] ($(#2)+(#4:#3)$)
      arc[start angle=#4,delta angle=\TikZArcDelta,radius=#3];%
  \fi
  \endgroup
}

\newcommand{\DrawMajorArc}[5]{%
  \begingroup
  \pgfmathsetmacro{\TikZMinorDelta}{mod((#5)-(#4)+540,360)-180}%
  \pgfmathtruncatemacro{\TikZArcValid}{abs(\TikZMinorDelta)>0.0001 ? 1 : 0}%
  \ifnum\TikZArcValid=0
    \PackageError{tikz-common}{Major arc endpoints must be distinct}{}%
  \else
    \pgfmathsetmacro{\TikZArcDelta}{\TikZMinorDelta>0 ? \TikZMinorDelta-360 : \TikZMinorDelta+360}%
    \draw[#1] ($(#2)+(#4:#3)$)
      arc[start angle=#4,delta angle=\TikZArcDelta,radius=#3];%
  \fi
  \endgroup
}

% Choose the simple arc from start to end that strictly contains throughAngle.
% Usage: \DrawArcThrough{mainline}{O}{\r}{180}{0}{60}
\newcommand{\DrawArcThrough}[6]{%
  \begingroup
  \pgfmathsetmacro{\TikZArcCCW}{mod((#6)-(#4)+360,360)}%
  \pgfmathsetmacro{\TikZArcThrough}{mod((#5)-(#4)+360,360)}%
  \pgfmathtruncatemacro{\TikZArcValid}{(\TikZArcCCW>0.0001) && (\TikZArcThrough>0.0001) && (abs(\TikZArcThrough-\TikZArcCCW)>0.0001) ? 1 : 0}%
  \ifnum\TikZArcValid=0
    \PackageError{tikz-common}{Arc endpoints must be distinct and through-angle must be internal}{}%
  \else
    \pgfmathsetmacro{\TikZArcDelta}{\TikZArcThrough<\TikZArcCCW ? \TikZArcCCW : \TikZArcCCW-360}%
    \draw[#1] ($(#2)+(#4:#3)$)
      arc[start angle=#4,delta angle=\TikZArcDelta,radius=#3];%
  \fi
  \endgroup
}
```
