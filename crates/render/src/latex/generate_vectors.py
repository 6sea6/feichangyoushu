"""Development-only fixed latex2mathml 3.81.1 oracle; never imports backend/storage."""
import argparse
import ast
import hashlib
import io
import json
import re
import random
import tarfile
import urllib.request
import unicodedata
import warnings
import platform
from pathlib import Path

import latex2mathml
import bs4
from bs4 import BeautifulSoup, XMLParsedAsHTMLWarning
from latex2mathml import commands, converter, tokenizer, walker, symbols_parser

ROOT = Path(__file__).resolve().parents[4]
HERE = Path(__file__).resolve().parent
VERSION = '3.81.1'
SDIST_SHA256 = 'c95add0c0fcdecad2d70567e0643050d5ea1149fb2e98a5d5792fb1c8eea2ed5'
SOURCE = Path(latex2mathml.__file__).parent
FILES = ['__init__.py', 'commands.py', 'converter.py', 'exceptions.py', 'symbols_parser.py', 'tokenizer.py', 'walker.py', 'unimathsymbols.txt']


def verify_upstream():
    metadata = json.load(urllib.request.urlopen('https://pypi.org/pypi/latex2mathml/3.81.1/json'))
    item = next(item for item in metadata['urls'] if item['packagetype'] == 'sdist')
    assert item['digests']['sha256'] == SDIST_SHA256
    payload = urllib.request.urlopen(item['url']).read()
    assert hashlib.sha256(payload).hexdigest() == SDIST_SHA256
    with tarfile.open(fileobj=io.BytesIO(payload), mode='r:gz') as archive:
        for name in FILES:
            old = archive.extractfile('latex2mathml-3.81.1/latex2mathml/' + name).read()
            assert old == (SOURCE / name).read_bytes(), name
    print('all installed oracle sources match SHA256-pinned PyPI sdist')


def literal(value):
    return json.dumps(value, ensure_ascii=False)


def generate_commands():
    lines = ['// Generated from unmodified latex2mathml 3.81.1 commands.py (MIT).',
             '// Regenerate with generate_vectors.py --commands; see PORTING.md.',
             'use std::collections::HashMap;', 'use std::sync::OnceLock;',
             "pub type CommandMap = HashMap<&'static str, (&'static str, Vec<(&'static str, &'static str)>)>;"]
    for name, value in vars(commands).items():
        if not name.isupper():
            continue
        if isinstance(value, str):
            lines.append(f'pub const {name}: &str = {literal(value)};')
        elif isinstance(value, tuple) and all(isinstance(item, str) for item in value):
            lines.append(f'pub const {name}: &[&str] = &[{", ".join(map(literal,value))}];')
    for name in ['PRIME_UPGRADE', 'EXTENSIBLE_ARROWS']:
        lines.extend([f"pub fn {name.lower()}() -> &'static HashMap<&'static str, &'static str> {{", "static DATA: OnceLock<HashMap<&'static str,&'static str>>=OnceLock::new();", 'DATA.get_or_init(|| HashMap::from(['])
        lines.extend(f'({literal(key)}, {literal(value)}),' for key, value in getattr(commands,name).items())
        lines.append(']))}')
    for name in ['BIG','BIG_OPEN_CLOSE','MSTYLE_SIZES','STYLES','CONVERSION_MAP','DIACRITICS']:
        lines.extend([f"pub fn {name.lower()}() -> &'static CommandMap {{", 'static DATA: OnceLock<CommandMap>=OnceLock::new();', 'DATA.get_or_init(|| HashMap::from(['])
        for key, (value, attrs) in getattr(commands,name).items():
            attrs = ', '.join(f'({literal(key)}, {literal(value)})' for key, value in attrs.items())
            lines.append(f'({literal(key)}, ({literal(value)}, vec![{attrs}])),' )
        lines.append(']))}')
    lines.append('pub fn font(command: &str, tag: &str, global: bool) -> Option<Option<&\'static str>> { match (global,command) {')
    for global_, name in [(False,'LOCAL_FONTS'),(True,'GLOBAL_FONTS')]:
        for key, value in getattr(commands,name).items():
            default = value.default_factory()
            def option(value):
                return 'None' if value is None else f'Some({literal(value)})'
            lines.append(f'({str(global_).lower()},{literal(key)}) => Some(match tag {{')
            lines.extend(f'{literal(tag)} => {option(variant)},' for tag,variant in value.items())
            lines.append(f'_ => {option(default)},' + '}),')
    lines.append('_=>None,}}')
    for global_, name in [(False,'LOCAL_FONTS'),(True,'GLOBAL_FONTS')]:
        lines.append(f'pub fn has_{"global" if global_ else "local"}_font(command:&str)->bool {{font(command,"",{str(global_).lower()}).is_some()}}')
    (HERE / 'commands.rs').write_text('\n'.join(lines)+'\n',encoding='utf-8')


def generate_unicode():
    decimal=[value for value in range(0x110000) if unicodedata.category(chr(value))=='Nd' and unicodedata.decimal(chr(value))==0]
    digits=[value for value in range(0x110000) if chr(value).isdigit()]
    ranges=[]
    for value in digits:
        if ranges and ranges[-1][1]+1==value:ranges[-1][1]=value
        else:ranges.append([value,value])
    lines=['// Generated from the fixed Python 3.12 Unicode '+unicodedata.unidata_version+' database.',
           '// Unicode data terms: vendor/LICENSE.unicode-v3; no runtime Python dependency.',
           'pub const DECIMAL_CLASS:&str=r"['+''.join('\\u{'+format(value,'x')+'}-\\u{'+format(value+9,'x')+'}' for value in decimal)+']";',
           'pub fn decimal(character:char)->Option<u32>{let value=character as u32;['+','.join(str(value)+'u32' for value in decimal)+'].into_iter().find_map(|start|if (start..start+10).contains(&value){Some(value-start)}else{None})}',
           'pub fn is_digit(character:char)->bool{let value=character as u32;['+','.join('('+str(low)+'u32,'+str(high)+'u32)' for low,high in ranges)+'].into_iter().any(|(low,high)|(low..=high).contains(&value))}']
    (HERE/'unicode.rs').write_text('\n'.join(lines)+'\n',encoding='utf-8')


def node(value):
    result = dict(value._asdict())
    if result['children'] is not None:
        result['children'] = list(map(node,result['children']))
    if result['attributes'] is not None:
        result['attributes'] = list(map(list,result['attributes'].items()))
    return result


CASES = [
    '', 'x', '12.34+.5+.', 'x_12^34', r'\frac12', r'\frac.12', r'\frac{1}{2}',
    r'\dfrac{x+1}{y-2}', r'\cfrac[l]{a}{b}', r'\sqrt{x}', r'\sqrt[3]{x+1}', r'\root 3 \of x',
    r'\left(\frac{x}{y}\right)', r'\left. x\middle|y\right\}', r'\left(x', r'\right)',
    "x''''''", "x'_1^2", r'x_1^2', r'x^2_1', 'x_', 'x_1_2', 'x^1^2',
    r'\begin{matrix}a&b\\c&d\end{matrix}', r'\begin{pmatrix}a&b\\c&d\end{pmatrix}',
    r'\begin{array}{r|cl}a&b&c\\d&e&f\end{array}', r'\begin{matrix*}[r]a&b\end{matrix*}',
    r'\begin{cases}x&x>0\\-x&x<0\end{cases}', r'\begin{align}x&=1\\y&=2\end{align}',
    r'\begin{align*}x&=1\\y&=2\end{align*}', r'\begin{split}x&=1\\y&=2\end{split}',
    r'\begin{matrix}x', r'\begin{matrix}[z]x\end{matrix}',
    r'\mathrm{kg}+\mathit{x}+\mathbf{v}+\mathsf{A}', r'\mathbb{R}+\mathcal{L}',
    r'\text{speed }\mathrm{m}\,\mathrm{s}^{-1}', r'\verb|a b $ c|', r'\textbf{bold $x$}',
    r'\newcommand{\foo}[2]{\frac{#1}{#2}}\foo{x}{y}', r'\def\foo#1#2{#1+#2}\foo{x}{y}',
    r'\DeclareMathOperator{\foo}{Foo}\foo(x)', r'\newenvironment{test}[1]{#1+}{-#1}\begin{test}{x}y\end{test}',
    r'\newcommand{\foo}{\foo}\foo', r'\unknowncommand{x}+\alpha+\Omega',
    r'\sum_{n=1}^{\infty}n', r'\int\limits_0^1x', r'\lim_{x\to0}x', r'x\limits_1',
    r'{a+b\over c+d}', r'{a\atop b}', r'{a\choose b}', r'{\brace}', r'{\over x}', r'{x\over}',
    r'\genfrac{(}{)}{0pt}{0}{a}{b}', r'\genfrac{(}{)}{0pt}{4}{a}{b}',
    r'\overset{a}{b}+\underset{c}{d}', r'\xrightarrow[under]{over}', r'\not\in+\not=',
    r'\hspace{2em}x\kern-1.5 pt y', r'\raise{2pt}{x}+\moveleft{1em}{y}',
    r'\rule{1em}{2pt}', r'\smash[t]{x}+\smash[b]{y}', r'\color{red}{x+y}',
    r'\textcolor{blue}{x}', r'\colorbox{yellow}{text}', r'\fcolorbox{red}{blue}{text}',
    r'\class{custom}{x}', r'\style{color:red}{x}', r'\href{https://example.invalid}{x}',
    r'\mathchoice{a}{b}{c}{d}', r'\sideset{_a^b}{_c^d}\sum', r'\skew{3}{\hat{x}}', r'\skew{x}{y}',
    r'\tag{1}x=2', r'\tag*{A}x=2', r'\unicode{x221E}', r'\unicode{8734}',
    r'\LaTeX+\TeX', r'\operatorname*{arg max}_{x}x', r'\begin{equation}x=1\end{equation}',
    'a%comment\nb', r'\%+\$+\_+\{+\}', r'\text{a & b < c}', r'\phantom{x}+\hphantom{y}+\vphantom{z}',
]

BOUNDARIES = [r'\frac',r'\frac{x}',r'\sqrt',r'\sqrt[]x',r'\sqrt[',r'\root\of x',r'\left',r'\left(x\right',
              r'\not',r'\text{%comment}',r'\text{}',r'\verb||',r'\verb!x!y',r'\verb x x',r'\verb!',
              r'\mathnormal{A}',r'\mathring{A}',r'\mathringfoo{A}',r'\mathfoo{A}',r'\mathbb {A}',
              r'\newcommand',r'\newcommand{\f}',r'\newcommand{\f}[x]{x}',r'\newcommand{\f}[2]{#1+#2}\f{x}',
              r'\newcommand{\f}[1][default]{#1}\f{x}',r'\def\f#1{#1}\f x',r'\newenvironment{e}{}{x}\begin{e}\end{e}',
              r'\newenvironment{e}{x}{y}\begin{e}z',r'\newcommand{\f}{}\f',r'\newcommand{\f}{x}\newcommand{\g}{\f}\g',
              r'\begin{matrix}\end{matrix}',r'\begin{matrix}{}x\end{matrix}',r'\begin{matrix}[rc|]x\end{matrix}',
              r'\begin{matrix}[rc]x&y\end{wrong}',r'\genfrac(){}{1}{x}{y}',r'\genfrac(){}{}{x}{y}',r'\genfrac',
              r'\skew{}x',r'\skew{²}{x}',r'\skew{٣}{x}',r'\hspace{}',r'\rule{1em}',r'\mathchoice a',
              r'\style{color:red}',r'\sideset{x}{y}{z}',r'\sideset{}{_1^2}{x}',r'\limits_1',r'x^2\nolimits_1',
              r'\xrightarrow[]x',r'\xrightarrow',r'\color{red}',r'\over',r'a\above1pt b',r'a\abovewithdelims()2pt b',
              'a\x1cb\x1fc',r'\begin  {matrix}x\end {matrix}',r'\operatorname{a  b}',r'\frac١٢',
              '1 in -1 in 2\tcm 3\x1cmm',r'\text{2 em}',r'\text{² em}',r'\text{\%}',r'\verb|% x|',
              r'x^\not\in y',r'\mathchoice{}{}{}{}',r'\newcommand{\f}[0]{x}\f']
BOUNDARIES += [r'\def\f#١{#١}\f{x}',r'\newcommand{\f}[١]{#١}\f{x}',
               r'\newcommand{\f}[1_0]{#1}\f a b c d e f g h i j',r'\newcommand{\f}[١]{#²}\f{x}',
               r'x_1_2\verbose', r'\skew{'+('9'*320)+r'}{x}']


def generate():
    assert latex2mathml.__version__ == VERSION
    cases = list(CASES) + list(BOUNDARIES)
    cases.extend(command + '{x}' for command in commands.COMMANDS_WITH_ONE_PARAMETER)
    cases.extend(command + '{a}{b}' for command in commands.COMMANDS_WITH_TWO_PARAMETERS)
    cases.extend(command + '{Ab12}' for command in commands.LOCAL_FONTS)
    cases.extend(command + '{x}' for command in commands.MSTYLE_SIZES)
    cases.extend(command + ' x' for command in commands.STYLES)
    cases.extend(command + ' x' for command in commands.GLOBAL_FONTS)
    cases = list(dict.fromkeys(cases))
    output = dict(version=VERSION,sdist_sha256=SDIST_SHA256,
                  oracle=dict(python=platform.python_version(),unicode=unicodedata.unidata_version,beautifulsoup=bs4.__version__),
                  formula_adapter_source_sha256=hashlib.sha256((ROOT/'backend/formulas.py').read_bytes()).hexdigest(),
                  source_sha256={name:hashlib.sha256((SOURCE/name).read_bytes()).hexdigest() for name in FILES},cases=[],
                  symbols=symbols_parser.SYMBOLS)
    for source in cases:
        for display in ['inline','block']:
            case = dict(source=source,display=display,tokens=[])
            try:
                for token in tokenizer.tokenize(source):case['tokens'].append(token)
            except Exception as error:
                case['token_error'] = dict(kind=type(error).__name__,message=str(error))
            try:
                case['nodes'] = list(map(node,walker.walk(source,display)))
            except Exception as error:
                case['walk_error'] = dict(kind=type(error).__name__,message=str(error))
            try:
                case['mathml'] = converter.convert(source,display=display)
            except Exception as error:
                case['convert_error'] = dict(kind=type(error).__name__,message=str(error))
            output['cases'].append(case)
    rng=random.Random(3811)
    pieces=['x','12','^2','_3',r'\alpha',r'\frac12',r'\text{space }',r'\verb|a$b|',r'\mathbb{R}',
            r'\mathring{x}',r'\mathfoo{z}',r'\operatorname*{foo bar}',r'\begin {matrix}',r'\end{matrix}',
            '%comment\n','\x1c','\t','-1.5 pt','1 em','١٢','²',r'\%','.',r'\colorbox{x}{y}']
    output['lexical']=[dict(source=source,tokens=list(tokenizer.tokenize(source,skip)),skip_comments=skip)
                       for source in [''.join(rng.choices(pieces,k=8)) for _ in range(120)] for skip in [True,False]]
    deep='{'*100+'x'+'}'*100
    output['deep']=[dict(source=deep,mathml=converter.convert(deep))]
    tree = ast.parse((ROOT/'backend/formulas.py').read_text(encoding='utf-8'))
    selected = [item for item in tree.body if isinstance(item,(ast.Assign,ast.FunctionDef))]
    namespace = dict(re=re,BeautifulSoup=BeautifulSoup)
    exec(compile(ast.Module(body=selected,type_ignores=[]),'backend/formulas.py','exec'),namespace)
    output['markup'] = []
    for markup in ['<p>比例 $\\frac{1}{2}$ 与 $$\\sqrt{x}$$。</p>',r'<p>\(x^2\) 与 \[y_1\]</p>',
                   r'<math><mtext>$x$</mtext></math><p>$y$</p><annotation>$z$</annotation>',
                   r'<p>坏式 $x_1_2$ 原文；未知命令 $\unknown{x}$。</p>',
                   r'<script>$x$</script><style>$x$</style><p>$a$ 和 $b$</p>',
                   r'<p title="$attribute$">$x$</p>', r'<p>\$x$ $$a\nb$$ \[c\nd\] \(e\nf\)</p>',
                   '<p>$$a\nb$$ 和 $c\nd$。</p>', r'<p>$x &lt; y$ &amp; $a &gt; b$</p>',
                   r'<!-- $x$ -->', r'<!-- no formula -->$x$',
                   r'<p>a<p>$x$', r'<table><tr><td>$x$</td></tr></table>',
                   r'<div class="  a  b " title="a > b & c">$x$<br><img src="x"></div>',
                   r'<p>&nbsp; &#x03b1; &unknown; $x$</p>',
                   r'<?xml version="1.0"?><p>$x$</p>', r'<!DOCTYPE html><p>$x$</p>',
                   r'<math display="inline"><mrow><mi>&#x03b1;</mi><mspace width="1em" /></mrow></math><p>$y$</p>',
                   '<pre> \n  $x$\n</pre><textarea> $y$ &amp; z </textarea>',
                   r'<script><p>$x$</p> &amp; y</script><style>p:after{content:"$x$"}</style>',
                   '<p>$x_1_2'+('待核对'*45)+'$</p>',r'<p>$$ $$ 与 $ $ 及 $$$$。</p>',
                   r'<p>$x_1_2$ 和 $\unknown{x}$、$\verb!$。</p>']:
        with warnings.catch_warnings():
            warnings.simplefilter('ignore',XMLParsedAsHTMLWarning)
            rendered,formula_warnings,sources = namespace['render_formulas'](markup)
        output['markup'].append(dict(source=markup,html=rendered,warnings=formula_warnings,sources=sources))
    return output


if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--check',action='store_true')
    parser.add_argument('--commands',action='store_true')
    parser.add_argument('--verify-upstream',action='store_true')
    args=parser.parse_args()
    if args.verify_upstream:
        verify_upstream()
    if args.commands:
        generate_commands()
        generate_unicode()
    else:
        path=HERE/'fixtures/latex3811.json'
        content=json.dumps(generate(),ensure_ascii=False,indent=2)+'\n'
        if args.check:
            assert path.read_text(encoding='utf-8')==content
            print('latex3811 fixed vectors match')
        else:
            path.parent.mkdir(exist_ok=True)
            path.write_text(content,encoding='utf-8')
            print(path)
