# 导出迁移审计与技术原型边界

2026-10-23。审计只读源码、协议、规则和测试，不读取正式数据库，不读取外部原课件，不导入具有数据库创建副作用的模块。本文的“当前”指本次源码快照，旧验收报告不作为新版验收结果。

## 当前有效入口

| 入口 | 实现证据 | 当前行为 |
| --- | --- | --- |
| 题篮及历史快照 | `backend/main.py:190` | 快照导出使用冻结题目、标题与设置；未指定快照时使用当前题篮；学生/教师版同入口 |
| 原资料目录 | `backend/main.py:316` | 校验题目ID并保序去重，目录公共标题与独立下载路径，答题空间设置同题篮 |
| 制作预览 | `backend/course_package.py:385` | 读取并校验包、在临时目录释放素材、构造课程路径与来源后调用公共导出；不需要数据库 |
| 三格式分流 | `backend/exports.py:643` | 格式限定html/docx/pdf；空题目拒绝；DOCX/PDF先共同打印整理再共同图行编排 |
| 课堂HTML | `backend/course_html.py:26` | 当前有效HTML实现，读取内置course_template；不是`exports.py:303`的旧HTML函数 |
| 原稿下载 | `backend/main.py:305` | 原PDF原字节恢复及SHA256校验；不通过任何重排导出算法 |

制作命令为`python -m backend.course_package preview <课程.zip> --output <独立目录> --formats html docx pdf`，入口位于`backend/course_package.py:421`。导入命令要求显式`--data-dir`；预览不导入工作区。

## 公共语义和排版依赖

1. `backend/exports.py:643`对打印格式调用`backend/print_content.py:412`，深拷贝输入，优先处理本地正文、兼容课程打印提示、精确续页重复条件、既有按素材SHA匹配的历史转写资源，再生成打印副本。不存在授权按新题号编写专用布局的依据。
2. `backend/print_content.py:118`执行打印HTML语义整理，调用页码引用识别与计算小问整理；`backend/calculation_layout.py:143`给明确计算语境中的各小问设置列数和留白。正文中相似编号的证明过程不应被当作计算表格。
3. `backend/figure_layout.py:40`计算物理尺寸；`backend/figure_layout.py:71`处理同题图组；`:188`保持大题正文自然文字行；`:306`处理相邻短题共用图行。参数为175mm正文宽、90mm短题最小文字宽、120mm大题最小文字宽、3mm图文横距、4mm图间距、1mm正文到图、2mm图后与图行距。
4. `backend/answer_space.py:16`定义5.5mm空行，按最终图组和文字测量计算自动抵扣；打印整理最终执行选择/填空零追加空行及计算小问留白。人工0行和2行、教师版隐藏作答区均为真实功能。
5. `backend/word_export.py:27`读取同一整理结果，用python-docx生成正文、OMML、图片、表格、两种奇偶页页脚；`backend/paper_export.py:152`生成同一整理结果的打印HTML，使用原生MathML。
6. 课堂HTML独立保留目录、来源切换、原题号、课堂续页、板书与图片操作；`backend/course_html.py:319`嵌入course-data/portable-state/pack-data。`backend/course_template/runtime.js:96`导航按需挂载并清理页面；`:23`及`:24`读写笔迹，`:140`暴露课堂操作。打印原型不能冒充这些功能的迁移。
7. `backend/runtime_revision.py:5`当前运行时遍历源码计算指纹；新版目标是构建时指纹，此行为须明确替换，不能把源码路径打包进运行期依赖。

## 公式链及难点

- 编辑入口`backend/main.py:59`先安全清理，再调用`backend/formulas.py:7`。该函数用BeautifulSoup遍历文本节点，识别四种LaTeX定界符，用安装的latex2mathml.converter.convert生成MathML；失败保留原定界文本并给出警告。已在math/script/style/annotation内的文本跳过。
- `backend/math_structure.py:8`仅在制作侧修复精确配对括号和上下标基底分组，不是全量公式解析器；不能把`)`单字的平方误当整段括号的平方。
- `backend/exports.py:426`目前MathML→OMML支持分式、根式、上下标、围栏、上下横线/极限、矩阵、空间。`backend/word_export.py:81`还有二次字形及括号/矩阵处理。完整迁移必须逐项保留，不可只证明有`m:f`标签。
- `backend/exports.py:516`的Pillow公式图主要用于排版宽度估计等兼容用途；当前PDF入口实际使用原生MathML。其旧docstring中“PDF figures”不能作为把公式栅格化的依据。
- 当前`requirements.txt`对latex2mathml仅规定下限；移植符号表前须记录实际安装版本、许可证和固定转换向量，依赖名称相同不能证明行为一致。

## 已核实差异

| 文档或目标表述 | 当前实现 | 处理要求 |
| --- | --- | --- |
| README开头称全部1263题，后段称1192题 | 本次未查询正式数据，数量不据此断言 | 保留为文档历史口径冲突，后续只在明确只读授权和独立副本上核对 |
| README称PDF由本机Edge输出 | `backend/paper_export.py:181`也接受Chrome及若干Chromium命令 | 新版WebView2路线是明确变更，旧性能环境须记录实际浏览器版本 |
| 原目标提及“当前SVG经ReportLab再PNG” | `backend/exports.py:154`优先CairoSVG，失败才用svglib→ReportLab PDF→PyMuPDF | 原型直接resvg，现有真实SVG覆盖与实际字体仍须检查 |
| 新目标PDF页码居中9pt，旧文件位置为基准 | `backend/paper_export.py:275`旧PDF居中9pt；DOCX`backend/word_export.py:50`奇数页左、偶数页右，且未单独设9pt | 原型DOCX按目标居中9pt，明确属于可见差异；PDF基线已按旧成果实测校准 |
| 打印规则正文称整题末只留一次 | 2026-10-23现行README计算补充及`calculation_layout.py:143`把留白分配到小问，整题末不重复 | 以明确计算语境语义、现行测试和成果确认，不删掉计算小问留白 |
| 目标重写后离线且无浏览器/Python | 当前启动器和PDF依赖本地HTTP及浏览器 | 旧实现保留基准，不能作为新离线发行已完成的证据 |

## 本crate实际完成范围

- `ExportDocument`为打印技术原型的明确模型，包含题号/类型、分值、正文、公式树、受审核答案、人工留白、PNG图和显式分页。不读取数据库或任意素材路径。
- 原型MathML采用严格XML子集解析，保留公式结构和数字/运算符/变量/普通文字角色；支持分式、根式、上下标、围栏、矩阵、横线及em空白。未知元素/属性、粗体mathvariant、极限/多重脚标等尚未移植能力显式拒绝，不静默替成图片。
- quick-xml+ZIP直接生成必要Open XML部件、原生可编辑公式、文字上下标、正斜体、PNG、居中9pt页码。PNG媒体内容使用输入原字节。临时文件完成生成后才发布。
- resvg直接生成PNG，支持内部defs/use，禁止外部引用、执行元素、动画和嵌入位图；当前原型范围比既有SVG更窄，不能据此启用正式导出。含文字SVG要求显式提供字体，不能静默丢字。不扫描系统字体。
- 打印HTML只用于离屏WebView2技术验证，包含原生MathML、data图、A4 CSS和字体/图片/两帧布局就绪信号。不含课堂板书、目录、按需挂载或保存流程。
- `add_page_numbers(input,output)`仅用于已生成的A4纵向PDF，克隆继承资源并添加标准Helvetica 9pt数字，居中计算；以q/Q包围原页流保证原图文变换不污染页码。拒绝旋转、非A4、CropBox变化、UserUnit变化、加密及异常页树；不重采样。仅536字节且SHA256完全匹配的已知Google/Skia sRGB图片字典改为DeviceRGB，其他ICC及原编码图像流保留。
- PDF页码基线为距底17.67pt，已以旧PDF实测校准；两页实际WebView2/WPS文件检查不等于全部排版通过。固定PDFium DLL串行校验、DirectWrite私有字体集合、备用字体完整字节嵌入原型已实现。LaTeX转换、全部语义/公共布局、完整课堂HTML仍未完成。
- `ExportFonts`默认优先首选系统字体、不复制微软字体；按需载入并严格校验固定备用字体及许可/声明SHA256。HTML嵌入data字体与许可；DOCX生成fontTable/关系和可逆odttf前缀混淆。WPS已实测22公式可编辑，但实际数学字体替代为Cambria Math，中文出现Noto ExtraLight，字体忠实度不可写为通过；Word尚未测。STIX Two Math不覆盖扩展文字字符U+1D62，常规数学样本和缺字扩展样本分开报告。

## 最小可重复验证

新原型：`cargo +stable run -p math-bank-render --example prototype -- <显式独立输出目录>`，生成prototype-print.html、prototype.docx、prototype-svg.png。使用项目锁定工具链时可省去+stable；本环境目前缺少可用MSVC SDK，编译和链接结果以根迁移记录为准。

旧对照：`.venv\Scripts\python.exe crates\render\examples\legacy_sample.py --output <显式独立输出目录>`。脚本在导入后端前把MATH_BANK_DATA_DIR设置为临时目录，完全用两道合成题及自造PNG，经现行export_questions生成三格式；保存依赖实际版本、单次时长/大小/SHA和输入不变检查。不查询正式data、不使用外部原资料、不作为性能中位数报告。

公共规则回归优先使用`tests/test_calculation_layout.py:46`（留白及身份无关）、`tests/test_continuation_context.py:17`（重复上下文）、`tests/test_export_options.py:33`（列数）、`tests/test_figure_sizing.py:34`（复杂度/尺寸）、`tests/test_composite_print.py:27`（复合图身份无关）、`tests/test_answer_space.py:93`（测量）、`tests/test_course_catalog.py:51`（目录身份无关）。不默认跑全库。

crate内新增测试检查有限MathML结构及拒绝边界、Open XML部件/图字节、身份无关、教师答案审核、人工留白、SVG本地引用与拒绝边界、HTML就绪信号、PDF继承资源及原图/ICC流保持。结构检查只证明原型可继续试验，不能替代真实渲染。

进入阶段2前仍须：隐藏WebView2实际打印多页PDF；测量CSS/API边距未叠加；实际打开Word或WPS并编辑原生公式；逐页检查公式、图文间距、纸型、分页、字体和页码；记录第二软件与实机触控未验证。字体资源、PDFium和WebView2二进制须锁版本及SHA并记录再分发许可证。未通过这些门槛不得宣布导出迁移完成或启用正式库。

API参考：[resvg](https://docs.rs/crate/resvg/0.47.0)、[quick-xml](https://docs.rs/quick-xml/0.39.0/quick_xml/)、[ZIP](https://docs.rs/zip/4.6.1/zip/)、[lopdf文档](https://docs.rs/lopdf/latest/lopdf/struct.Document.html)。实际编译使用根Cargo.lock锁定依赖；API网页本身不是构建或验收证据。
