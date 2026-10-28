// Generated from unmodified latex2mathml 3.81.1 commands.py (MIT).
// Regenerate with generate_vectors.py --commands; see PORTING.md.
use std::collections::HashMap;
use std::sync::OnceLock;
pub type CommandMap = HashMap<&'static str, (&'static str, Vec<(&'static str, &'static str)>)>;
pub const OPENING_BRACE: &str = "{";
pub const CLOSING_BRACE: &str = "}";
pub const BRACES: &str = "{}";
pub const OPENING_BRACKET: &str = "[";
pub const CLOSING_BRACKET: &str = "]";
pub const SUBSUP: &str = "_^";
pub const SUBSCRIPT: &str = "_";
pub const SUPERSCRIPT: &str = "^";
pub const APOSTROPHE: &str = "'";
pub const PRIME: &str = "\\prime";
pub const DPRIME: &str = "\\dprime";
pub const TRPRIME: &str = "\\trprime";
pub const QPRIME: &str = "\\qprime";
pub const LEFT: &str = "\\left";
pub const MIDDLE: &str = "\\middle";
pub const RIGHT: &str = "\\right";
pub const ABOVE: &str = "\\above";
pub const ABOVEWITHDELIMS: &str = "\\abovewithdelims";
pub const ATOP: &str = "\\atop";
pub const ATOPWITHDELIMS: &str = "\\atopwithdelims";
pub const BINOM: &str = "\\binom";
pub const BRACE: &str = "\\brace";
pub const BRACK: &str = "\\brack";
pub const CFRAC: &str = "\\cfrac";
pub const CHOOSE: &str = "\\choose";
pub const DBINOM: &str = "\\dbinom";
pub const DFRAC: &str = "\\dfrac";
pub const FRAC: &str = "\\frac";
pub const GENFRAC: &str = "\\genfrac";
pub const OVER: &str = "\\over";
pub const TBINOM: &str = "\\tbinom";
pub const TFRAC: &str = "\\tfrac";
pub const ROOT: &str = "\\root";
pub const SQRT: &str = "\\sqrt";
pub const OVERSET: &str = "\\overset";
pub const STACKREL: &str = "\\stackrel";
pub const UNDERSET: &str = "\\underset";
pub const ACUTE: &str = "\\acute";
pub const BAR: &str = "\\bar";
pub const BREVE: &str = "\\breve";
pub const CHECK: &str = "\\check";
pub const DOT: &str = "\\dot";
pub const DDOT: &str = "\\ddot";
pub const DDDOT: &str = "\\dddot";
pub const DDDDOT: &str = "\\ddddot";
pub const GRAVE: &str = "\\grave";
pub const HAT: &str = "\\hat";
pub const MATHRING: &str = "\\mathring";
pub const OVERBRACE: &str = "\\overbrace";
pub const OVERBRACKET: &str = "\\overbracket";
pub const OVERLEFTARROW: &str = "\\overleftarrow";
pub const OVERLEFTRIGHTARROW: &str = "\\overleftrightarrow";
pub const OVERLINE: &str = "\\overline";
pub const OVERPAREN: &str = "\\overparen";
pub const OVERRIGHTARROW: &str = "\\overrightarrow";
pub const TILDE: &str = "\\tilde";
pub const UNDERBAR: &str = "\\underbar";
pub const UNDERBRACE: &str = "\\underbrace";
pub const UNDERBRACKET: &str = "\\underbracket";
pub const UNDERLEFTARROW: &str = "\\underleftarrow";
pub const UNDERLINE: &str = "\\underline";
pub const UNDERPAREN: &str = "\\underparen";
pub const UNDERRIGHTARROW: &str = "\\underrightarrow";
pub const UNDERLEFTRIGHTARROW: &str = "\\underleftrightarrow";
pub const VEC: &str = "\\vec";
pub const WIDECHECK: &str = "\\widecheck";
pub const WIDEHAT: &str = "\\widehat";
pub const WIDETILDE: &str = "\\widetilde";
pub const XLEFTARROW: &str = "\\xleftarrow";
pub const XLEFTHARPOONDOWN: &str = "\\xleftharpoondown";
pub const XLEFTHARPOONUP: &str = "\\xleftharpoonup";
pub const XLEFTRIGHTARROW: &str = "\\xleftrightarrow";
pub const XLEFTRIGHTHARPOONS: &str = "\\xleftrightharpoons";
pub const XLONGEQUAL: &str = "\\xlongequal";
pub const XMAPSTO: &str = "\\xmapsto";
pub const XRIGHTARROW: &str = "\\xrightarrow";
pub const XRIGHTHARPOONDOWN: &str = "\\xrightharpoondown";
pub const XRIGHTHARPOONUP: &str = "\\xrightharpoonup";
pub const XRIGHTLEFTHARPOONS: &str = "\\xrightleftharpoons";
pub const XTOFROM: &str = "\\xtofrom";
pub const XTWOHEADLEFTARROW: &str = "\\xtwoheadleftarrow";
pub const XTWOHEADRIGHTARROW: &str = "\\xtwoheadrightarrow";
pub const XHOOKLEFTARROW: &str = "\\xhookleftarrow";
pub const XHOOKRIGHTARROW: &str = "\\xhookrightarrow";
pub const XLEFTARROWUPPER: &str = "\\xLeftarrow";
pub const XRIGHTARROWUPPER: &str = "\\xRightarrow";
pub const XLEFTRIGHTARROWUPPER: &str = "\\xLeftrightarrow";
pub const EMPH: &str = "\\emph";
pub const HREF: &str = "\\href";
pub const TEXT: &str = "\\text";
pub const TEXTBF: &str = "\\textbf";
pub const TEXTIT: &str = "\\textit";
pub const TEXTMD: &str = "\\textmd";
pub const TEXTNORMAL: &str = "\\textnormal";
pub const TEXTRM: &str = "\\textrm";
pub const TEXTSF: &str = "\\textsf";
pub const TEXTTT: &str = "\\texttt";
pub const TEXTUP: &str = "\\textup";
pub const BEGIN: &str = "\\begin";
pub const END: &str = "\\end";
pub const LIMITS: &str = "\\limits";
pub const NOLIMITS: &str = "\\nolimits";
pub const INTEGRAL: &str = "\\int";
pub const SUMMATION: &str = "\\sum";
pub const PRODUCT: &str = "\\prod";
pub const LIMIT: &[&str] = &["\\lim", "\\sup", "\\inf", "\\max", "\\min"];
pub const NEWCOMMAND: &str = "\\newcommand";
pub const NEWENVIRONMENT: &str = "\\newenvironment";
pub const DEF: &str = "\\def";
pub const DECLAREMATHOPERATOR: &str = "\\DeclareMathOperator";
pub const OPERATORNAME: &str = "\\operatorname";
pub const OPERATORNAMESTAR: &str = "\\operatorname*";
pub const OPERATORNAMEWITHLIMITS: &str = "\\operatornamewithlimits";
pub const LBRACE: &str = "\\{";
pub const FUNCTIONS: &[&str] = &[
    "\\arccos", "\\arcctg", "\\arcsin", "\\arctan", "\\arctg", "\\ch", "\\cos", "\\cosh",
    "\\cosec", "\\cot", "\\cotg", "\\coth", "\\csc", "\\ctg", "\\cth", "\\deg", "\\dim", "\\exp",
    "\\hom", "\\ker", "\\ln", "\\lg", "\\log", "\\sec", "\\sh", "\\sin", "\\sinh", "\\tan",
    "\\tanh", "\\tg", "\\th",
];
pub const ARGMAX: &str = "\\argmax";
pub const ARGMIN: &str = "\\argmin";
pub const DETERMINANT: &str = "\\det";
pub const GCD: &str = "\\gcd";
pub const INTOP: &str = "\\intop";
pub const INJLIM: &str = "\\injlim";
pub const LIMINF: &str = "\\liminf";
pub const LIMSUP: &str = "\\limsup";
pub const PLIM: &str = "\\plim";
pub const PR: &str = "\\Pr";
pub const PROJLIM: &str = "\\projlim";
pub const VARINJLIM: &str = "\\varinjlim";
pub const VARLIMINF: &str = "\\varliminf";
pub const VARLIMSUP: &str = "\\varlimsup";
pub const VARPROJLIM: &str = "\\varprojlim";
pub const MOD: &str = "\\mod";
pub const PMOD: &str = "\\pmod";
pub const POD: &str = "\\pod";
pub const BMOD: &str = "\\bmod";
pub const HDASHLINE: &str = "\\hdashline";
pub const HLINE: &str = "\\hline";
pub const HFIL: &str = "\\hfil";
pub const NONUMBER: &str = "\\nonumber";
pub const NOTAG: &str = "\\notag";
pub const CASES: &str = "\\cases";
pub const EQALIGN: &str = "\\eqalign";
pub const EQALIGNNO: &str = "\\eqalignno";
pub const DISPLAYLINES: &str = "\\displaylines";
pub const SMALLMATRIX: &str = "\\smallmatrix";
pub const SUBSTACK: &str = "\\substack";
pub const SPLIT: &str = "\\split";
pub const ALIGN: &str = "\\align";
pub const ALIGNSTAR: &str = "\\align*";
pub const MATRICES: &[&str] = &[
    "\\matrix",
    "\\matrix*",
    "\\pmatrix",
    "\\pmatrix*",
    "\\bmatrix",
    "\\bmatrix*",
    "\\Bmatrix",
    "\\Bmatrix*",
    "\\vmatrix",
    "\\vmatrix*",
    "\\Vmatrix",
    "\\Vmatrix*",
    "\\array",
    "\\substack",
    "\\cases",
    "\\displaylines",
    "\\eqalign",
    "\\eqalignno",
    "\\smallmatrix",
    "\\split",
    "\\align",
    "\\align*",
];
pub const BACKSLASH: &str = "\\";
pub const CARRIAGERETURN: &str = "\\cr";
pub const COLON: &str = "\\:";
pub const COMMA: &str = "\\,";
pub const DOUBLEBACKSLASH: &str = "\\\\";
pub const ENSPACE: &str = "\\enspace";
pub const EXCLAMATION: &str = "\\!";
pub const GREATERTHAN: &str = "\\>";
pub const HSKIP: &str = "\\hskip";
pub const HSPACE: &str = "\\hspace";
pub const KERN: &str = "\\kern";
pub const MKERN: &str = "\\mkern";
pub const MSKIP: &str = "\\mskip";
pub const MSPACE: &str = "\\mspace";
pub const NEGTHINSPACE: &str = "\\negthinspace";
pub const NEGMEDSPACE: &str = "\\negmedspace";
pub const NEGTHICKSPACE: &str = "\\negthickspace";
pub const NOBREAKSPACE: &str = "\\nobreakspace";
pub const SPACE: &str = "\\space";
pub const SPACEUPPER: &str = "\\Space";
pub const THICKSPACE: &str = "\\thickspace";
pub const THINSPACE: &str = "\\thinspace";
pub const QQUAD: &str = "\\qquad";
pub const QUAD: &str = "\\quad";
pub const SEMICOLON: &str = "\\;";
pub const BM: &str = "\\bm";
pub const BLACKBOARDBOLD: &str = "\\Bbb";
pub const BOLD: &str = "\\bold";
pub const BOLDSYMBOL: &str = "\\boldsymbol";
pub const MIT: &str = "\\mit";
pub const OLDSTYLE: &str = "\\oldstyle";
pub const PMB: &str = "\\pmb";
pub const SCR: &str = "\\scr";
pub const TT: &str = "\\tt";
pub const MATH: &str = "\\math";
pub const MATHBB: &str = "\\mathbb";
pub const MATHBF: &str = "\\mathbf";
pub const MATHCAL: &str = "\\mathcal";
pub const MATHFRAK: &str = "\\mathfrak";
pub const MATHIT: &str = "\\mathit";
pub const MATHRM: &str = "\\mathrm";
pub const MATHCHOICE: &str = "\\mathchoice";
pub const MATHBIN: &str = "\\mathbin";
pub const MATHCLOSE: &str = "\\mathclose";
pub const MATHINNER: &str = "\\mathinner";
pub const MATHNORMAL: &str = "\\mathnormal";
pub const MATHOP: &str = "\\mathop";
pub const MATHOPEN: &str = "\\mathopen";
pub const MATHORD: &str = "\\mathord";
pub const MATHPUNCT: &str = "\\mathpunct";
pub const MATHREL: &str = "\\mathrel";
pub const MATHSCR: &str = "\\mathscr";
pub const MATHSF: &str = "\\mathsf";
pub const MATHSFIT: &str = "\\mathsfit";
pub const MATHTT: &str = "\\mathtt";
pub const BRA: &str = "\\bra";
pub const BRAKET: &str = "\\braket";
pub const BCANCEL: &str = "\\bcancel";
pub const BOXED: &str = "\\boxed";
pub const CANCEL: &str = "\\cancel";
pub const CLASS: &str = "\\class";
pub const CLAP: &str = "\\clap";
pub const LLAP: &str = "\\llap";
pub const MATHCLAP: &str = "\\mathclap";
pub const MATHLLAP: &str = "\\mathllap";
pub const MATHRLAP: &str = "\\mathrlap";
pub const FBOX: &str = "\\fbox";
pub const HBOX: &str = "\\hbox";
pub const KET: &str = "\\ket";
pub const MBOX: &str = "\\mbox";
pub const RLAP: &str = "\\rlap";
pub const COLOR: &str = "\\color";
pub const COLORBOX: &str = "\\colorbox";
pub const FCOLORBOX: &str = "\\fcolorbox";
pub const TEXTCOLOR: &str = "\\textcolor";
pub const FOOTNOTESIZE: &str = "\\footnotesize";
pub const DISPLAYSTYLE: &str = "\\displaystyle";
pub const TEXTSTYLE: &str = "\\textstyle";
pub const SCRIPTSTYLE: &str = "\\scriptstyle";
pub const SCRIPTSCRIPTSTYLE: &str = "\\scriptscriptstyle";
pub const STYLE: &str = "\\style";
pub const HPHANTOM: &str = "\\hphantom";
pub const MATHSTRUT: &str = "\\mathstrut";
pub const PHANTOM: &str = "\\phantom";
pub const STRUT: &str = "\\strut";
pub const VCENTER: &str = "\\vcenter";
pub const VPHANTOM: &str = "\\vphantom";
pub const MATH_NON_FONT_COMMANDS: &[&str] = &[
    "\\mathring",
    "\\mathbin",
    "\\mathchoice",
    "\\mathclose",
    "\\mathinner",
    "\\mathop",
    "\\mathopen",
    "\\mathord",
    "\\mathpunct",
    "\\mathrel",
    "\\mathstrut",
];
pub const IDOTSINT: &str = "\\idotsint";
pub const LATEX: &str = "\\LaTeX";
pub const TEX: &str = "\\TeX";
pub const LEFTROOT: &str = "\\leftroot";
pub const LOWER: &str = "\\lower";
pub const MOVELEFT: &str = "\\moveleft";
pub const MOVERIGHT: &str = "\\moveright";
pub const RAISE: &str = "\\raise";
pub const RULE: &str = "\\rule";
pub const SHOVELEFT: &str = "\\shoveleft";
pub const SHOVERIGHT: &str = "\\shoveright";
pub const SMASH: &str = "\\smash";
pub const SOUT: &str = "\\sout";
pub const SIDESET: &str = "\\sideset";
pub const SKEW: &str = "\\skew";
pub const TAG: &str = "\\tag";
pub const TAGSTAR: &str = "\\tag*";
pub const UNICODE: &str = "\\unicode";
pub const UPROOT: &str = "\\uproot";
pub const VERB: &str = "\\verb";
pub const XCANCEL: &str = "\\xcancel";
pub const NOT: &str = "\\not";
pub const COMMANDS_WITH_ONE_PARAMETER: &[&str] = &[
    "\\acute",
    "\\bar",
    "\\bcancel",
    "\\Bbb",
    "\\bm",
    "\\bold",
    "\\bra",
    "\\braket",
    "\\boldsymbol",
    "\\boxed",
    "\\cancel",
    "\\breve",
    "\\check",
    "\\dot",
    "\\ddot",
    "\\dddot",
    "\\ddddot",
    "\\grave",
    "\\hat",
    "\\hphantom",
    "\\ket",
    "\\mathbin",
    "\\mathclap",
    "\\mathclose",
    "\\mathinner",
    "\\mathllap",
    "\\mathop",
    "\\mathopen",
    "\\mathord",
    "\\mathpunct",
    "\\mathrel",
    "\\mathrlap",
    "\\mathring",
    "\\mit",
    "\\mod",
    "\\oldstyle",
    "\\overbrace",
    "\\overbracket",
    "\\overleftarrow",
    "\\overleftrightarrow",
    "\\overline",
    "\\overparen",
    "\\overrightarrow",
    "\\phantom",
    "\\pmb",
    "\\unicode",
    "\\pmod",
    "\\pod",
    "\\scr",
    "\\shoveleft",
    "\\shoveright",
    "\\sout",
    "\\tilde",
    "\\tt",
    "\\underbar",
    "\\underbrace",
    "\\underbracket",
    "\\underleftarrow",
    "\\underline",
    "\\underparen",
    "\\underrightarrow",
    "\\underleftrightarrow",
    "\\vec",
    "\\vcenter",
    "\\vphantom",
    "\\widecheck",
    "\\widehat",
    "\\widetilde",
    "\\xcancel",
];
pub const COMMANDS_WITH_TWO_PARAMETERS: &[&str] = &[
    "\\binom",
    "\\cfrac",
    "\\dbinom",
    "\\dfrac",
    "\\frac",
    "\\overset",
    "\\stackrel",
    "\\tbinom",
    "\\tfrac",
    "\\underset",
];
pub fn prime_upgrade() -> &'static HashMap<&'static str, &'static str> {
    static DATA: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            ("\\prime", "\\dprime"),
            ("\\dprime", "\\trprime"),
            ("\\trprime", "\\qprime"),
        ])
    })
}
pub fn extensible_arrows() -> &'static HashMap<&'static str, &'static str> {
    static DATA: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            ("\\xleftarrow", "&#x2190;"),
            ("\\xleftharpoondown", "&#x21BD;"),
            ("\\xleftharpoonup", "&#x21BC;"),
            ("\\xleftrightarrow", "&#x2194;"),
            ("\\xleftrightharpoons", "&#x21CB;"),
            ("\\xlongequal", "&#x003D;"),
            ("\\xmapsto", "&#x21A6;"),
            ("\\xrightarrow", "&#x2192;"),
            ("\\xrightharpoondown", "&#x21C1;"),
            ("\\xrightharpoonup", "&#x21C0;"),
            ("\\xrightleftharpoons", "&#x21CC;"),
            ("\\xtofrom", "&#x21C4;"),
            ("\\xtwoheadleftarrow", "&#x219E;"),
            ("\\xtwoheadrightarrow", "&#x21A0;"),
            ("\\xhookleftarrow", "&#x21A9;"),
            ("\\xhookrightarrow", "&#x21AA;"),
            ("\\xLeftarrow", "&#x21D0;"),
            ("\\xRightarrow", "&#x21D2;"),
            ("\\xLeftrightarrow", "&#x21D4;"),
        ])
    })
}
pub fn big() -> &'static CommandMap {
    static DATA: OnceLock<CommandMap> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            (
                "\\Bigg",
                ("mo", vec![("minsize", "2.470em"), ("maxsize", "2.470em")]),
            ),
            (
                "\\bigg",
                ("mo", vec![("minsize", "2.047em"), ("maxsize", "2.047em")]),
            ),
            (
                "\\Big",
                ("mo", vec![("minsize", "1.623em"), ("maxsize", "1.623em")]),
            ),
            (
                "\\big",
                ("mo", vec![("minsize", "1.2em"), ("maxsize", "1.2em")]),
            ),
        ])
    })
}
pub fn big_open_close() -> &'static CommandMap {
    static DATA: OnceLock<CommandMap> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            (
                "\\Biggl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.470em"),
                        ("maxsize", "2.470em"),
                    ],
                ),
            ),
            (
                "\\Biggm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.470em"),
                        ("maxsize", "2.470em"),
                    ],
                ),
            ),
            (
                "\\Biggr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.470em"),
                        ("maxsize", "2.470em"),
                    ],
                ),
            ),
            (
                "\\biggl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.047em"),
                        ("maxsize", "2.047em"),
                    ],
                ),
            ),
            (
                "\\biggm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.047em"),
                        ("maxsize", "2.047em"),
                    ],
                ),
            ),
            (
                "\\biggr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.047em"),
                        ("maxsize", "2.047em"),
                    ],
                ),
            ),
            (
                "\\Bigl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.623em"),
                        ("maxsize", "1.623em"),
                    ],
                ),
            ),
            (
                "\\Bigm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.623em"),
                        ("maxsize", "1.623em"),
                    ],
                ),
            ),
            (
                "\\Bigr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.623em"),
                        ("maxsize", "1.623em"),
                    ],
                ),
            ),
            (
                "\\bigl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.2em"),
                        ("maxsize", "1.2em"),
                    ],
                ),
            ),
            (
                "\\bigm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.2em"),
                        ("maxsize", "1.2em"),
                    ],
                ),
            ),
            (
                "\\bigr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.2em"),
                        ("maxsize", "1.2em"),
                    ],
                ),
            ),
        ])
    })
}
pub fn mstyle_sizes() -> &'static CommandMap {
    static DATA: OnceLock<CommandMap> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            ("\\Huge", ("mstyle", vec![("mathsize", "2.49em")])),
            ("\\huge", ("mstyle", vec![("mathsize", "2.07em")])),
            ("\\LARGE", ("mstyle", vec![("mathsize", "1.73em")])),
            ("\\Large", ("mstyle", vec![("mathsize", "1.44em")])),
            ("\\large", ("mstyle", vec![("mathsize", "1.2em")])),
            ("\\footnotesize", ("mstyle", vec![("mathsize", "0.85em")])),
            ("\\normalsize", ("mstyle", vec![("mathsize", "1em")])),
            ("\\scriptsize", ("mstyle", vec![("mathsize", "0.7em")])),
            ("\\small", ("mstyle", vec![("mathsize", "0.85em")])),
            ("\\tiny", ("mstyle", vec![("mathsize", "0.5em")])),
            ("\\Tiny", ("mstyle", vec![("mathsize", "0.6em")])),
        ])
    })
}
pub fn styles() -> &'static CommandMap {
    static DATA: OnceLock<CommandMap> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            (
                "\\displaystyle",
                (
                    "mstyle",
                    vec![("displaystyle", "true"), ("scriptlevel", "0")],
                ),
            ),
            (
                "\\textstyle",
                (
                    "mstyle",
                    vec![("displaystyle", "false"), ("scriptlevel", "0")],
                ),
            ),
            (
                "\\scriptstyle",
                (
                    "mstyle",
                    vec![("displaystyle", "false"), ("scriptlevel", "1")],
                ),
            ),
            (
                "\\scriptscriptstyle",
                (
                    "mstyle",
                    vec![("displaystyle", "false"), ("scriptlevel", "2")],
                ),
            ),
        ])
    })
}
pub fn conversion_map() -> &'static CommandMap {
    static DATA: OnceLock<CommandMap> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            ("\\matrix", ("mtable", vec![])),
            ("\\matrix*", ("mtable", vec![])),
            ("\\pmatrix", ("mtable", vec![])),
            ("\\pmatrix*", ("mtable", vec![])),
            ("\\bmatrix", ("mtable", vec![])),
            ("\\bmatrix*", ("mtable", vec![])),
            ("\\Bmatrix", ("mtable", vec![])),
            ("\\Bmatrix*", ("mtable", vec![])),
            ("\\vmatrix", ("mtable", vec![])),
            ("\\vmatrix*", ("mtable", vec![])),
            ("\\Vmatrix", ("mtable", vec![])),
            ("\\Vmatrix*", ("mtable", vec![])),
            ("\\array", ("mtable", vec![])),
            ("\\substack", ("mtable", vec![])),
            ("\\cases", ("mtable", vec![])),
            (
                "\\displaylines",
                (
                    "mtable",
                    vec![
                        ("rowspacing", "0.5em"),
                        ("columnspacing", "1em"),
                        ("displaystyle", "true"),
                    ],
                ),
            ),
            (
                "\\eqalign",
                (
                    "mtable",
                    vec![("displaystyle", "true"), ("columnspacing", "0em")],
                ),
            ),
            (
                "\\eqalignno",
                (
                    "mtable",
                    vec![("displaystyle", "true"), ("columnspacing", "0em")],
                ),
            ),
            (
                "\\smallmatrix",
                (
                    "mtable",
                    vec![("rowspacing", "0.1em"), ("columnspacing", "0.2778em")],
                ),
            ),
            (
                "\\split",
                (
                    "mtable",
                    vec![
                        ("displaystyle", "true"),
                        ("columnspacing", "0em"),
                        ("rowspacing", "3pt"),
                    ],
                ),
            ),
            (
                "\\align",
                (
                    "mtable",
                    vec![("displaystyle", "true"), ("rowspacing", "3pt")],
                ),
            ),
            (
                "\\align*",
                (
                    "mtable",
                    vec![("displaystyle", "true"), ("rowspacing", "3pt")],
                ),
            ),
            ("_", ("msub", vec![])),
            ("^", ("msup", vec![])),
            ("_^", ("msubsup", vec![])),
            ("\\binom", ("mfrac", vec![("linethickness", "0")])),
            ("\\cfrac", ("mfrac", vec![])),
            ("\\dbinom", ("mfrac", vec![("linethickness", "0")])),
            ("\\dfrac", ("mfrac", vec![])),
            ("\\frac", ("mfrac", vec![])),
            ("\\genfrac", ("mfrac", vec![])),
            ("\\tbinom", ("mfrac", vec![("linethickness", "0")])),
            ("\\tfrac", ("mfrac", vec![])),
            ("\\acute", ("mover", vec![])),
            ("\\bar", ("mover", vec![])),
            ("\\breve", ("mover", vec![])),
            ("\\check", ("mover", vec![])),
            ("\\dot", ("mover", vec![])),
            ("\\ddot", ("mover", vec![])),
            ("\\dddot", ("mover", vec![])),
            ("\\ddddot", ("mover", vec![])),
            ("\\grave", ("mover", vec![])),
            ("\\hat", ("mover", vec![("accent", "true")])),
            ("\\limits", ("munderover", vec![])),
            ("\\mathring", ("mover", vec![])),
            ("\\overbrace", ("mover", vec![])),
            ("\\overbracket", ("mover", vec![])),
            ("\\overleftarrow", ("mover", vec![])),
            ("\\overleftrightarrow", ("mover", vec![])),
            ("\\overline", ("mover", vec![])),
            ("\\overparen", ("mover", vec![])),
            ("\\overrightarrow", ("mover", vec![])),
            ("\\tilde", ("mover", vec![])),
            ("\\overset", ("mover", vec![])),
            ("\\stackrel", ("mover", vec![])),
            ("\\underbar", ("munder", vec![])),
            ("\\underbrace", ("munder", vec![])),
            ("\\underbracket", ("munder", vec![])),
            ("\\underleftarrow", ("munder", vec![])),
            ("\\underline", ("munder", vec![])),
            ("\\underparen", ("munder", vec![])),
            ("\\underrightarrow", ("munder", vec![])),
            ("\\underleftrightarrow", ("munder", vec![])),
            ("\\underset", ("munder", vec![])),
            ("\\vec", ("mover", vec![])),
            ("\\widecheck", ("mover", vec![])),
            ("\\widehat", ("mover", vec![])),
            ("\\widetilde", ("mover", vec![])),
            ("\\:", ("mspace", vec![("width", "0.222em")])),
            ("\\,", ("mspace", vec![("width", "0.167em")])),
            ("\\\\", ("mspace", vec![("linebreak", "newline")])),
            ("\\enspace", ("mspace", vec![("width", "0.5em")])),
            ("\\!", ("mspace", vec![("width", "negativethinmathspace")])),
            ("\\>", ("mspace", vec![("width", "0.222em")])),
            ("\\hskip", ("mspace", vec![])),
            ("\\hspace", ("mspace", vec![])),
            ("\\kern", ("mspace", vec![])),
            ("\\mkern", ("mspace", vec![])),
            ("\\mskip", ("mspace", vec![])),
            ("\\mspace", ("mspace", vec![])),
            (
                "\\negthinspace",
                ("mspace", vec![("width", "negativethinmathspace")]),
            ),
            (
                "\\negmedspace",
                ("mspace", vec![("width", "negativemediummathspace")]),
            ),
            (
                "\\negthickspace",
                ("mspace", vec![("width", "negativethickmathspace")]),
            ),
            (
                "\\thickspace",
                ("mspace", vec![("width", "thickmathspace")]),
            ),
            ("\\thinspace", ("mspace", vec![("width", "thinmathspace")])),
            ("\\qquad", ("mspace", vec![("width", "2em")])),
            ("\\quad", ("mspace", vec![("width", "1em")])),
            ("\\;", ("mspace", vec![("width", "0.278em")])),
            ("\\Space", ("mspace", vec![("width", "0.5em")])),
            (
                "\\clap",
                ("mpadded", vec![("lspace", "-0.5width"), ("width", "0px")]),
            ),
            (
                "\\llap",
                ("mpadded", vec![("lspace", "-1width"), ("width", "0px")]),
            ),
            (
                "\\mathclap",
                ("mpadded", vec![("lspace", "-0.5width"), ("width", "0px")]),
            ),
            (
                "\\mathllap",
                ("mpadded", vec![("lspace", "-1width"), ("width", "0px")]),
            ),
            ("\\mathrlap", ("mpadded", vec![("width", "0px")])),
            ("\\rlap", ("mpadded", vec![("width", "0px")])),
            ("\\shoveleft", ("mpadded", vec![("lspace", "0")])),
            (
                "\\shoveright",
                ("mpadded", vec![("lspace", "0"), ("width", "0")]),
            ),
            (
                "\\bcancel",
                ("menclose", vec![("notation", "downdiagonalstrike")]),
            ),
            ("\\boxed", ("menclose", vec![("notation", "box")])),
            (
                "\\cancel",
                ("menclose", vec![("notation", "updiagonalstrike")]),
            ),
            ("\\fbox", ("menclose", vec![("notation", "box")])),
            (
                "\\sout",
                ("menclose", vec![("notation", "horizontalstrike")]),
            ),
            (
                "\\xcancel",
                (
                    "menclose",
                    vec![("notation", "updiagonalstrike downdiagonalstrike")],
                ),
            ),
            (
                "\\Bigg",
                ("mo", vec![("minsize", "2.470em"), ("maxsize", "2.470em")]),
            ),
            (
                "\\bigg",
                ("mo", vec![("minsize", "2.047em"), ("maxsize", "2.047em")]),
            ),
            (
                "\\Big",
                ("mo", vec![("minsize", "1.623em"), ("maxsize", "1.623em")]),
            ),
            (
                "\\big",
                ("mo", vec![("minsize", "1.2em"), ("maxsize", "1.2em")]),
            ),
            (
                "\\Biggl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.470em"),
                        ("maxsize", "2.470em"),
                    ],
                ),
            ),
            (
                "\\Biggm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.470em"),
                        ("maxsize", "2.470em"),
                    ],
                ),
            ),
            (
                "\\Biggr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.470em"),
                        ("maxsize", "2.470em"),
                    ],
                ),
            ),
            (
                "\\biggl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.047em"),
                        ("maxsize", "2.047em"),
                    ],
                ),
            ),
            (
                "\\biggm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.047em"),
                        ("maxsize", "2.047em"),
                    ],
                ),
            ),
            (
                "\\biggr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "2.047em"),
                        ("maxsize", "2.047em"),
                    ],
                ),
            ),
            (
                "\\Bigl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.623em"),
                        ("maxsize", "1.623em"),
                    ],
                ),
            ),
            (
                "\\Bigm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.623em"),
                        ("maxsize", "1.623em"),
                    ],
                ),
            ),
            (
                "\\Bigr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.623em"),
                        ("maxsize", "1.623em"),
                    ],
                ),
            ),
            (
                "\\bigl",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.2em"),
                        ("maxsize", "1.2em"),
                    ],
                ),
            ),
            (
                "\\bigm",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.2em"),
                        ("maxsize", "1.2em"),
                    ],
                ),
            ),
            (
                "\\bigr",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("minsize", "1.2em"),
                        ("maxsize", "1.2em"),
                    ],
                ),
            ),
            ("\\Huge", ("mstyle", vec![("mathsize", "2.49em")])),
            ("\\huge", ("mstyle", vec![("mathsize", "2.07em")])),
            ("\\LARGE", ("mstyle", vec![("mathsize", "1.73em")])),
            ("\\Large", ("mstyle", vec![("mathsize", "1.44em")])),
            ("\\large", ("mstyle", vec![("mathsize", "1.2em")])),
            ("\\footnotesize", ("mstyle", vec![("mathsize", "0.85em")])),
            ("\\normalsize", ("mstyle", vec![("mathsize", "1em")])),
            ("\\scriptsize", ("mstyle", vec![("mathsize", "0.7em")])),
            ("\\small", ("mstyle", vec![("mathsize", "0.85em")])),
            ("\\tiny", ("mstyle", vec![("mathsize", "0.5em")])),
            ("\\Tiny", ("mstyle", vec![("mathsize", "0.6em")])),
            ("\\lim", ("mo", vec![])),
            ("\\sup", ("mo", vec![])),
            ("\\inf", ("mo", vec![])),
            ("\\max", ("mo", vec![])),
            ("\\min", ("mo", vec![])),
            (
                "\\left",
                (
                    "mo",
                    vec![("stretchy", "true"), ("fence", "true"), ("form", "prefix")],
                ),
            ),
            (
                "\\middle",
                (
                    "mo",
                    vec![
                        ("stretchy", "true"),
                        ("fence", "true"),
                        ("lspace", "0.05em"),
                        ("rspace", "0.05em"),
                    ],
                ),
            ),
            (
                "\\right",
                (
                    "mo",
                    vec![("stretchy", "true"), ("fence", "true"), ("form", "postfix")],
                ),
            ),
            ("\\color", ("mstyle", vec![])),
            ("\\colorbox", ("mpadded", vec![])),
            ("\\fcolorbox", ("mpadded", vec![])),
            ("\\smash", ("mpadded", vec![])),
            (
                "\\displaystyle",
                (
                    "mstyle",
                    vec![("displaystyle", "true"), ("scriptlevel", "0")],
                ),
            ),
            (
                "\\textstyle",
                (
                    "mstyle",
                    vec![("displaystyle", "false"), ("scriptlevel", "0")],
                ),
            ),
            (
                "\\scriptstyle",
                (
                    "mstyle",
                    vec![("displaystyle", "false"), ("scriptlevel", "1")],
                ),
            ),
            (
                "\\scriptscriptstyle",
                (
                    "mstyle",
                    vec![("displaystyle", "false"), ("scriptlevel", "2")],
                ),
            ),
            ("\\sqrt", ("msqrt", vec![])),
            ("\\root", ("mroot", vec![])),
            ("\\emph", ("mtext", vec![("mathvariant", "italic")])),
            ("\\href", ("mrow", vec![])),
            ("\\text", ("mtext", vec![])),
            ("\\textbf", ("mtext", vec![("mathvariant", "bold")])),
            ("\\textit", ("mtext", vec![("mathvariant", "italic")])),
            ("\\textmd", ("mtext", vec![])),
            ("\\textnormal", ("mtext", vec![])),
            ("\\textrm", ("mtext", vec![])),
            ("\\textsf", ("mtext", vec![("mathvariant", "sans-serif")])),
            ("\\texttt", ("mtext", vec![("mathvariant", "monospace")])),
            ("\\tag", ("mtext", vec![])),
            ("\\tag*", ("mtext", vec![])),
            ("\\textup", ("mtext", vec![])),
            ("\\verb", ("mtext", vec![("mathvariant", "monospace")])),
            ("\\hbox", ("mtext", vec![])),
            ("\\mbox", ("mtext", vec![])),
            ("\\hphantom", ("mphantom", vec![])),
            ("\\phantom", ("mphantom", vec![])),
            ("\\lower", ("mpadded", vec![])),
            (
                "\\mathbin",
                ("mo", vec![("lspace", "0.22em"), ("rspace", "0.22em")]),
            ),
            (
                "\\mathclose",
                (
                    "mo",
                    vec![("stretchy", "false"), ("lspace", "0em"), ("rspace", "0em")],
                ),
            ),
            ("\\mathinner", ("mpadded", vec![])),
            ("\\mathop", ("mo", vec![])),
            (
                "\\mathopen",
                (
                    "mo",
                    vec![("stretchy", "false"), ("lspace", "0em"), ("rspace", "0em")],
                ),
            ),
            ("\\mathord", ("mi", vec![])),
            (
                "\\mathpunct",
                (
                    "mo",
                    vec![
                        ("separator", "true"),
                        ("lspace", "0em"),
                        ("rspace", "0.17em"),
                    ],
                ),
            ),
            ("\\mathrel", ("mo", vec![])),
            ("\\moveleft", ("mpadded", vec![])),
            ("\\moveright", ("mpadded", vec![])),
            ("\\raise", ("mpadded", vec![])),
            ("\\vcenter", ("mpadded", vec![])),
            ("\\vphantom", ("mphantom", vec![])),
            ("\\bra", ("mrow", vec![])),
            ("\\braket", ("mrow", vec![])),
            ("\\ket", ("mrow", vec![])),
            ("\\sideset", ("mrow", vec![])),
            ("\\skew", ("mrow", vec![])),
            ("\\mod", ("mi", vec![])),
            ("\\pmod", ("mi", vec![])),
            ("\\pod", ("mi", vec![])),
            ("\\bmod", ("mo", vec![])),
            ("\\xleftarrow", ("mover", vec![])),
            ("\\xleftharpoondown", ("mover", vec![])),
            ("\\xleftharpoonup", ("mover", vec![])),
            ("\\xleftrightarrow", ("mover", vec![])),
            ("\\xleftrightharpoons", ("mover", vec![])),
            ("\\xlongequal", ("mover", vec![])),
            ("\\xmapsto", ("mover", vec![])),
            ("\\xrightarrow", ("mover", vec![])),
            ("\\xrightharpoondown", ("mover", vec![])),
            ("\\xrightharpoonup", ("mover", vec![])),
            ("\\xrightleftharpoons", ("mover", vec![])),
            ("\\xtofrom", ("mover", vec![])),
            ("\\xtwoheadleftarrow", ("mover", vec![])),
            ("\\xtwoheadrightarrow", ("mover", vec![])),
            ("\\xhookleftarrow", ("mover", vec![])),
            ("\\xhookrightarrow", ("mover", vec![])),
            ("\\xLeftarrow", ("mover", vec![])),
            ("\\xRightarrow", ("mover", vec![])),
            ("\\xLeftrightarrow", ("mover", vec![])),
        ])
    })
}
pub fn diacritics() -> &'static CommandMap {
    static DATA: OnceLock<CommandMap> = OnceLock::new();
    DATA.get_or_init(|| {
        HashMap::from([
            ("\\acute", ("&#x000B4;", vec![])),
            ("\\bar", ("&#x000AF;", vec![("stretchy", "true")])),
            ("\\breve", ("&#x002D8;", vec![])),
            ("\\check", ("&#x002C7;", vec![])),
            ("\\dot", ("&#x002D9;", vec![])),
            ("\\ddot", ("&#x000A8;", vec![])),
            ("\\dddot", ("&#x020DB;", vec![])),
            ("\\ddddot", ("&#x020DC;", vec![])),
            ("\\grave", ("&#x00060;", vec![])),
            ("\\hat", ("&#x0005E;", vec![])),
            ("\\mathring", ("&#x002DA;", vec![])),
            ("\\overbrace", ("&#x23DE;", vec![])),
            ("\\overbracket", ("&#x23B4;", vec![("stretchy", "true")])),
            ("\\overleftarrow", ("&#x02190;", vec![])),
            ("\\overleftrightarrow", ("&#x02194;", vec![])),
            ("\\overline", ("&#x02015;", vec![("accent", "true")])),
            ("\\overparen", ("&#x023DC;", vec![])),
            ("\\overrightarrow", ("&#x02192;", vec![])),
            ("\\tilde", ("&#x0007E;", vec![("stretchy", "false")])),
            (
                "\\underbar",
                ("&#x02015;", vec![("stretchy", "true"), ("accent", "true")]),
            ),
            ("\\underbrace", ("&#x23DF;", vec![])),
            ("\\underbracket", ("&#x23B5;", vec![("stretchy", "true")])),
            ("\\underleftarrow", ("&#x02190;", vec![])),
            ("\\underleftrightarrow", ("&#x02194;", vec![])),
            ("\\underline", ("&#x02015;", vec![("accent", "true")])),
            ("\\underparen", ("&#x023DD;", vec![])),
            ("\\underrightarrow", ("&#x02192;", vec![])),
            ("\\vec", ("&#x02192;", vec![("stretchy", "true")])),
            ("\\widecheck", ("&#x002C7;", vec![("stretchy", "true")])),
            ("\\widehat", ("&#x0005E;", vec![])),
            ("\\widetilde", ("&#x0007E;", vec![])),
        ])
    })
}
pub fn font(command: &str, tag: &str, global: bool) -> Option<Option<&'static str>> {
    match (global, command) {
        (false, "\\Bbb") => Some(match tag {
            "fence" => None,
            _ => Some("double-struck"),
        }),
        (false, "\\bm") => Some(match tag {
            "fence" => None,
            _ => Some("bold-italic"),
        }),
        (false, "\\bold") => Some(match tag {
            "fence" => None,
            _ => Some("bold"),
        }),
        (false, "\\boldsymbol") => Some(match tag {
            "mi" => Some("bold-italic"),
            "mtext" => None,
            _ => Some("bold"),
        }),
        (false, "\\mathbb") => Some(match tag {
            "fence" => None,
            _ => Some("double-struck"),
        }),
        (false, "\\mathbf") => Some(match tag {
            "fence" => None,
            _ => Some("bold"),
        }),
        (false, "\\mathcal") => Some(match tag {
            "fence" => None,
            _ => Some("script"),
        }),
        (false, "\\mathfrak") => Some(match tag {
            "fence" => None,
            _ => Some("fraktur"),
        }),
        (false, "\\mathit") => Some(match tag {
            "fence" => None,
            _ => Some("italic"),
        }),
        (false, "\\mathrm") => Some(match tag {
            "mi" => Some("normal"),
            _ => None,
        }),
        (false, "\\mathscr") => Some(match tag {
            "fence" => None,
            _ => Some("script"),
        }),
        (false, "\\mathsf") => Some(match tag {
            "mi" => Some("sans-serif"),
            _ => None,
        }),
        (false, "\\mathsfit") => Some(match tag {
            "mi" => Some("sans-serif-italic"),
            _ => None,
        }),
        (false, "\\mathtt") => Some(match tag {
            "fence" => None,
            _ => Some("monospace"),
        }),
        (false, "\\mathnormal") => Some(match tag {
            "mi" => Some("normal"),
            _ => None,
        }),
        (false, "\\mit") => Some(match tag {
            "fence" => None,
            "mi" => None,
            _ => Some("italic"),
        }),
        (false, "\\oldstyle") => Some(match tag {
            "fence" => None,
            _ => Some("normal"),
        }),
        (false, "\\pmb") => Some(match tag {
            "fence" => None,
            _ => Some("bold"),
        }),
        (false, "\\scr") => Some(match tag {
            "fence" => None,
            _ => Some("script"),
        }),
        (false, "\\tt") => Some(match tag {
            "fence" => None,
            _ => Some("monospace"),
        }),
        (true, "\\rm") => Some(match tag {
            "mi" => Some("normal"),
            _ => None,
        }),
        (true, "\\bf") => Some(match tag {
            "mi" => Some("bold"),
            _ => None,
        }),
        (true, "\\it") => Some(match tag {
            "mi" => Some("italic"),
            _ => None,
        }),
        (true, "\\sf") => Some(match tag {
            "mi" => Some("sans-serif"),
            _ => None,
        }),
        (true, "\\tt") => Some(match tag {
            "mi" => Some("monospace"),
            _ => None,
        }),
        (true, "\\cal") => Some(match tag {
            "fence" => None,
            _ => Some("script"),
        }),
        (true, "\\frak") => Some(match tag {
            "fence" => None,
            _ => Some("fraktur"),
        }),
        _ => None,
    }
}
pub fn has_local_font(command: &str) -> bool {
    font(command, "", false).is_some()
}
pub fn has_global_font(command: &str) -> bool {
    font(command, "", true).is_some()
}
