# 固定 LaTeX 兼容移植

## 基准与许可

- 本机对照实现为 `latex2mathml 3.81.1`，不是 requirements.txt 的宽松下限 `>=3.77`。
- 固定上游标签 `3.81.1`，标注标签对象 `994752d5553ab813ffb8a17e049a1b3893b4cc80`，提交 `fb724a91658cf41d2fad0192da0845b05446f208`。
- [PyPI 固定版本元数据](https://pypi.org/pypi/latex2mathml/3.81.1/json)；sdist SHA256 `c95add0c0fcdecad2d70567e0643050d5ea1149fb2e98a5d5792fb1c8eea2ed5`。
- 上游程序代码使用 MIT；`vendor/LICENSE.latex2mathml-MIT` 来自固定提交的 [LICENSE](https://raw.githubusercontent.com/roniemartinez/latex2mathml/fb724a91658cf41d2fad0192da0845b05446f208/LICENSE)，SHA256 `4ac1e1da07f6b343d54191c5e1716840534e08591b3f9eaec90d6800cdc47543`。
- 符号资源另受 LPPL 1.3 或更高版本约束，不能只登记 MIT。原资源版权、许可说明及文件名保持不变，未修改内容。`vendor/unimathsymbols.txt` 与本机及固定上游提交逐字节相同，SHA256 `74ef8954efaf01dc1fb131313ef6d7f7b741c4f78e30f6d6d3600b9dd5a55aee`。
- LPPL 全文来自 [LaTeX Project 官方 1.3c 文本](https://www.latex-project.org/lppl/lppl-1-3c.txt)，保存为 `vendor/LICENSE.unimathsymbols-LPPL-1.3c`，SHA256 `3d262cdf34dafa6955f703c634a8c238ec44109bc8dd6ef34fb7aa54809f7e66`。
- 这些开发期资料不要求用户安装 Python；运行时只加载 Rust 和内置静态资源，不加载或执行旧 Python 模块。
- `unicode.rs` 固定 Python 3.12.6 / Unicode 15.0.0 的 `decimal` 与 `isdigit` 属性，避免 Rust/regex 升级改变旧词法与整数错误语义。数据许可保存在 `vendor/LICENSE.unicode-v3`，来自 [Unicode 官方许可](https://www.unicode.org/license.txt)，本次保存 SHA256 `e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96`。该许可、上述 MIT 与 LPPL 文件应随分发保留。

本次通过 `generate_vectors.py --verify-upstream` 在内存读取固定 PyPI sdist，先核对整个压缩包 SHA256，再逐字节核对本机八个文件，没有从正式题库导出或执行旧存储模块。固定文件 SHA256：

| 文件 | SHA256 |
| --- | --- |
| `__init__.py` | `c40e46a96819a9b4efd1351e3a2c01a4e93c0f8f226c496c648d4e19312786e9` |
| `commands.py` | `715a444fe656056d122216806c48d48e1fc3d51109b0bfc6a8a1d9c28c275d7c` |
| `converter.py` | `d0e0ddc1684bb64706921144311f372b3a2fabc6f4e0082d3e0c91d0a9dccce1` |
| `exceptions.py` | `cc5d713dc9554524f3bd91cfb2e8ccbff6cd2139c7356ec9be2e3083468143ad` |
| `symbols_parser.py` | `b40945e814d20efbfb2b115ec96bbe246067e089db05dabde7dadad7099a0286` |
| `tokenizer.py` | `09c491e1299e12ab8059682104be6b7076d402b290c5a8b0bbbec7558a147a8d` |
| `walker.py` | `829a59f9f2f9b19fff8a8a9dd597273ebea1c391daee8a184498622d612421f3` |
| `unimathsymbols.txt` | `74ef8954efaf01dc1fb131313ef6d7f7b741c4f78e30f6d6d3600b9dd5a55aee` |

正文旧适配来自 `backend/formulas.py`，SHA256 `67dca21a09537c5d9f7211a57b3c65574e8982836a27cc7d3ddebe9c876cc2a2`；对照使用 BeautifulSoup 4.14.3。生成器仅用 AST 提取该纯函数和常量，不导入 `backend` 或 `storage`。

## 顺序与验收门槛

1. 固定符号表、别名优先级、tokenizer 和错误类别，分别与本机 3.81.1 的固定向量比较。
2. 迁移 walker AST（token、children、delimiter、alignment、text、attributes、modifier），覆盖分组、上下标、根式、分式、括号、矩阵、命令参数。
3. 补齐环境、样式、运算符 limits、字体、宏与宏深度 100。不能把未迁移的命令当作支持成功。
4. 对照 converter 的 MathML 结构与属性，涵盖表格对齐、定界符、正斜体、单位与文本、重音、编号和显示模式。
5. 迁移 `backend.formulas.render_formulas` 的正文适配：四种分隔符，跳过已有 math/script/style/annotation，按次序保留公式源码；旧转换异常时保留原式并使用相同警告文本。
6. 从正常编辑及导出入口验证原生可编辑 OMML、实际 PDF/WebView2 排版。不能仅凭 parser 单元测试宣布完整公式兼容。

## 本批实现与接口

- `commands.rs`：全部固定命令常量、命令分组、字体默认值/覆盖、MathML 转换表、重音和箭头表。
- `symbols.rs`：4054 个符号及别名逐项对照；原始 LPPL 数据保持字节不变。
- `tokenizer.rs`：全部有序匹配分支、注释开关、单位、字体符号与 verb 行为；`tokenize` 返回 `Result<Vec<String>, LatexError>`。walker 内部保留错误出现的位置，避免后面的坏 `\\verb` 覆盖前面的上下标错误。
- `walker.rs`：完整旧命令分支、Node 七个字段、上下标/多重 prime、分式/根式/定界符、样式、矩阵/环境、宏定义/展开和原有异常类别与消息。自定义宏和未知命令遵循固定旧实现，不按名称猜测成功或失败。
- `converter.rs`：MathML 树、ElementTree 序列化后 sax unescape 的既有规则、属性插入顺序、字体/单位/文本模式、矩阵/编号、持续宏状态与 reset。`Converter::convert_in` / `convert_to_element_in` 保留传入父元素追加及异常时的部分树语义；`Converter::new` 支持自定义命名空间与显示模式。
- `markup.rs`：四种分隔符、逐文本节点顺序、已有 math/script/style/annotation 跳过、未知实体和 HTMLParser 风格属性/空元素序列化，以及旧异常时的原式与中文警告。该函数不承担 HTML 安全清理；调用方沿用旧流程，在进入与返回时采用共享安全清理规则。

供正常编辑入口调用的稳定接口：

```rust
latex::render_formulas(markup: &str) -> Result<FormulaRender, LatexError>
// FormulaRender { html: String, warnings: Vec<String>, sources: Vec<String> }
latex::convert(latex: &str, display: &str) -> Result<String, LatexError>
```

分隔式中的旧转换异常保留原始分隔式，并增加 `公式未能自动转换，请人工校对：` 加前 120 个 Unicode 字符的原稿。源码顺序与重复项保留。未知命令若旧实现输出普通标识符，仍照旧输出，不擅自变成 warning。`InputLimitError` 单独返回，不能作为某种正常语法不受支持的依据。

## 验收与安全预算

固定样例包括 556 个 tokenizer/walker/完整转换状态，另有 424 个 converter 源码状态（共 980 个完整源码转换对照）、240 个固定种子的词法样例、4054 个符号映射、13 个手造 AST/错误边界、2 个持续状态会话、4 个父元素/自定义命名空间/异常部分树样例、23 个正文适配样例。覆盖分式、根式、上下标、括号、矩阵、正斜体、单位、宏、环境、未知式、异常消息与原稿警告。

测试命令为 `cargo test -p math-bank-render --locked --offline --lib latex::`。`generate_vectors.py --check` 检查固定向量；`--commands` 从固定模块重新生成原生静态命令和 Unicode 表。`fixtures/generate_converter_vectors.py` 重新生成 converter 专有向量。这些脚本仅是开发期对照，用户端没有 Python 依赖。

2026-10-25 本批 GNU 1.94.0 调试构建 12/12 通过（0.34s），固定向量复核通过，限定目录 rustfmt 已执行。另以相同 GNU rustc 对独立数学模块进行 `-C opt-level=3 -C debuginfo=0` 优化编译，12/12 通过（0.19s），涵盖深栈与队列放大反例；这是数学模块优化代码验证，不能冒充完整桌面 release 构建或安装包验收。

Windows 默认调试线程栈无法安全执行原有 100 步宏展开，因此公开转换入口使用一个 32MiB 有界 scoped worker 栈。thread-local 标记保证转换器、walker、文本内嵌数学及正文多公式的嵌套入口复用同一线程，宏/环境递归不再创建新栈。测试包含合法 100 层括号、旧宏 100 深度、600 层恶意嵌套和宏队列放大，确认没有用降低旧宏深度规避兼容。

安全预算：单公式 1MiB、累计与待处理 token 队列各 200000、解析嵌套 512；正文 16MiB、HTML 节点 200000、嵌套 512。超限返回独立错误，执行不读取资产、文件系统、网络或旧模块。所有向量都是虚构表达式，不读取正式 data。

## 集成验收边界

上述公共数学层已经完成固定旧转换功能的移植与对照。本目录的测试不能替代产品入口验收：正常编辑/保存接线、原生可编辑 OMML、实际 PDF 和 WebView2 排版由对应集成测试确认。HTML 适配验收针对旧/新共享清理入口产生的安全正文及所列边界，不把浏览器对任意破损 HTML 的修复当作数学语法支持。上游 Python 命令行参数解析和包分发脚本不进入用户运行时。

固定输入限制与节点/递归预算属于恶意输入防护，超限单独报告；不得把安全超限与旧转换器正常支持的语法混为一谈。
