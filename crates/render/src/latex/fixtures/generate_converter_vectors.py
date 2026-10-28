"""Development-only converter branch oracle. Requires the fixed latex2mathml 3.81.1.

No workspace data is read. Generated MathML and ASTs are static Rust test fixtures.
The upstream converter is MIT; see ../vendor/LICENSE.latex2mathml-MIT.
"""
import hashlib
import json
from pathlib import Path

import latex2mathml
from latex2mathml import commands as c, converter, walker

assert latex2mathml.__version__ == "3.81.1"


def node(value):
    result = value._asdict()
    if result["children"] is not None:
        result["children"] = [node(child) for child in result["children"]]
    if result["attributes"] is not None:
        result["attributes"] = list(result["attributes"].items())
    return result


sources = [
    r"\hbox{hello $x^2$ world}", r"\hbox{$x$}", r"\hbox{a$$b}",
    r"\hbox{\$a $x$ \$b}", r"\hbox{a\\b $x$ c\d}",
    r"\mathbf{\hbox{a $x$ b}}", r"\boldsymbol{\hbox{a $x$ b}}",
    r"\hbox{ $\alpha$ }", r"\text{a < b & c > d}", r'\text{quoted " text}',
    r"\verb|a < b & c > d|", r"\tag{中文}x", r"\tag*{无括号}x",
    r"\unicode{x2211}", r"\unicode{1F600}", r"\unicode{}",
    r"\rule{1em}{2ex}", r"\rule[-1ex]{2em}{3ex}",
    r"\skew{3}\hat{x}", r"\skew{-3}\vec{x}",
    r"\sideset{_a^b}{_c^d}\sum", r"\sideset{}{_c}\prod",
    r"\bra{x}\ket{y}\braket{z}", r"\TeX\LaTeX", r"\mathbf{\LaTeX}",
    r"\bmod\mod{x}\pmod{y}\pod{z}",
    r"\begin{array}{|r|lc|}\hline a&b&c\\\hdashline d&e&f\\\hline\end{array}",
    r"\begin{array}{rl}a\hfil&\hfil b\\\hfil c&d\hfil\end{array}",
    r"\begin{array}{rcl}a&b&\end{array}", r"\begin{array}{rcl}a&b\\\end{array}",
    r"\begin{align}a&=b\\c&=d\nonumber\\e&=f\notag\\g&=h\end{align}",
    r"\begin{align}a&=b&c&=d\\e&=f&g&=h\\\end{align}",
    r"\begin{align*}a&=b\\c&=d\end{align*}",
    r"\left. x\middle|y\right\rangle", r"\binom{n}{k}\dbinom{n}{k}\tbinom{n}{k}",
    r"\genfrac{[}{]}{0pt}{1}{a}{b}", r"\genfrac{.}{)}{1pt}{0}{a}{b}",
    r"\leftroot{2}\uproot{3}\sqrt[4]{x}",
    r"\argmax_a^b \gcd_a^b \intop_a^b \liminf_a^b \varprojlim_a^b",
    r"\mathop{x}\limits_a^b \sum\nolimits_a^b \overbrace{x}^{a}_{b} \underbrace{x}_{a}^{b}",
    r"\sum\limits^a \sum\limits_a \overbrace{x}^a \underbrace{x}_a",
    r"\operatorname{中文}_a^b \operatorname*{中文}_a^b \operatornamewithlimits{f}_a^b",
    "٣x ²x Ⅷx 𝟘x 𞥐x", r"\unknown foo", r"\mathunknown{x}",
    r"\mathbb{9x+\text{words}(y)}", r"\mathrm{9x+\text{words}(y)}",
    r"\not\in\not x\mathstrut\strut\idotsint", r"f''''''",
    r"\| \smallint \ \nobreakspace \space ~ \sin \cos \ln",
]

for command in c.LOCAL_FONTS:
    sources.append(command + r"{9x+\text{words}(y)\alpha\sum}")
for command in c.GLOBAL_FONTS:
    sources.append(command + r" 9x+\text{words}(y)\alpha\sum")
for command in c.DIACRITICS:
    sources.append(command + "{xy}")
for command in c.EXTENSIBLE_ARROWS:
    sources.extend([command + "{above}", command + "[below]{above}"])
for command in c.MATRICES:
    if command == r"\array":
        sources.append(command + r"{rl}{a&b\\c&d}")
    else:
        sources.append(command + r"{a&b\\c&d}")
for command in c.MSTYLE_SIZES:
    sources.append("x{" + command + " a+b}y")
for command in c.STYLES:
    sources.append("x{" + command + r" \binom{a}{b}}y")
for command in (c.CFRAC, c.DFRAC, c.TFRAC, c.FRAC, c.SQRT, c.ROOT):
    sources.append(command + "{x}{y}")
for command in (c.FBOX,c.LLAP,c.RLAP,c.CLAP,c.COLORBOX,c.FCOLORBOX,c.MBOX,c.TEXTBF,c.TEXTIT,c.TEXTSF,c.TEXTTT):
    arguments = "{red}{a b}" if command == c.COLORBOX else "{red}{blue}{a b}" if command == c.FCOLORBOX else "{a b}"
    sources.append(command + arguments)
for command in (c.HPHANTOM,c.VPHANTOM,c.PHANTOM,c.MATHCLAP,c.MATHLLAP,c.MATHRLAP,c.BCANCEL,c.CANCEL,c.XCANCEL,c.SOUT,c.BOXED,c.VCENTER):
    sources.append(command + "{xy}")

cases = []
for source in dict.fromkeys(sources):
    for display in ("inline", "block"):
        case = {"source": source, "display": display}
        try:
            case["nodes"] = [node(n) for n in walker.walk(source, display)]
        except Exception as error:
            case["walk_error"] = {"kind": type(error).__name__, "message": str(error)}
        try:
            case["mathml"] = converter.convert(source, display=display)
        except Exception as error:
            case["convert_error"] = {"kind": type(error).__name__, "message": str(error)}
        cases.append(case)

ast_cases = []
for name, nodes in [
    ("rule missing width", [walker.Node(c.RULE)]),
    ("unicode without argument", [walker.Node(c.UNICODE)]),
    ("rule missing height", [walker.Node(c.RULE, attributes={"width":"1em"})]),
    ("skew missing child", [walker.Node(c.SKEW, children=())]),
    ("skew child missing children", [walker.Node(c.SKEW, children=(walker.Node("x"),))]),
    ("sideset missing operands", [walker.Node(c.SIDESET, children=(walker.Node("x"),))]),
    ("sideset extra operands", [walker.Node(c.SIDESET, children=(walker.Node("x"),)*3)]),
    ("short fraction delimiters", [walker.Node(c.FRAC, children=(), delimiter="(")]),
    ("invalid multiprime count", [walker.Node(walker.MULTIPRIMES, text="invalid")]),
    ("negative multiprime count", [walker.Node(walker.MULTIPRIMES, text="-2")]),
    ("python number prefix and numeric classes", [walker.Node(token) for token in ("12abc", "٣x", "²x", "Ⅷx", "𝟘x", "𞥐x")]),
    ("middle unknown symbol", [walker.Node(c.MIDDLE, text=r"\unknown")]),
    ("attribute overrides preserve insertion order", [walker.Node(c.LEFT, delimiter="(", attributes={"stretchy":"false", "fence":"false", "new":"x"}, children=())]),
]:
    case = {"name": name, "nodes": [node(n) for n in nodes]}
    instance = converter.Converter()
    tree = converter.Element("math", {"xmlns":instance.xmlns,"display":instance.display})
    row = converter.SubElement(tree,"mrow")
    try:
        instance._convert_group(iter(nodes),row)
        case["mathml"] = instance._convert(tree)
    except Exception as error:
        case["convert_error"] = {"kind":type(error).__name__, "message":str(error)}
    ast_cases.append(case)

sessions = []
for name, sources in [
    ("numbered align counter", [r"\begin{align}a&=b\\c&=d\end{align}", r"\begin{align}e&=f\end{align}"]),
    ("persistent macros and nested hbox math", [r"\newcommand{\squareme}[1]{#1^2}x", r"\squareme{x}+\hbox{area $\squareme{y}$}"]),
]:
    instance = converter.Converter()
    session = {"name": name, "cases": []}
    for source in sources:
        session["cases"].append({"source":source, "mathml":instance.convert(source)})
    session["equation_counter"] = instance.equation_counter
    session["macros"] = {key:[value[0],value[1]] for key,value in instance.macros.items()}
    sessions.append(session)

parents=[]
for source in [r'\frac{1}{2}',r'',r'x_1_2',r'\unicode{x2211}']:
    instance=converter.Converter(xmlns='urn:custom-math',display='block')
    parent=converter.Element('parent',{'keep':'yes'})
    converter.SubElement(parent,'existing').text='before'
    case={'source':source,'xmlns':instance.xmlns,'display':instance.display}
    try:case['mathml']=instance.convert(source,parent=parent)
    except Exception as error:case['convert_error']={'kind':type(error).__name__,'message':str(error)}
    case['parent']=instance._convert(parent)
    parents.append(case)
data = {"version":"3.81.1", "converter_sha256":hashlib.sha256(Path(converter.__file__).read_bytes()).hexdigest(), "cases":cases,"ast_cases":ast_cases,"sessions":sessions,"parents":parents}
Path(__file__).with_name("converter3811.json").write_text(json.dumps(data,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
print(f"fixed {len(cases)} source, {len(ast_cases)} AST and {len(sessions)} session vectors")
