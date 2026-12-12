"""Fixed drawing, repair and independent review contracts."""

import json
import re

FENCE = chr(96) * 3
PROMPT_VERSION = "v6_tnr_100cap"
VERDICT_RANK = {"PASS": 3, "MINOR_FIXABLE": 2, "FAIL": 1}
FIELDS = {"qid", "round", "verdict", "needs_revision", "score_100", "summary_zh",
          "source_corrections", "fatal_errors", "visual_diffs", "fix_instructions"}

DRAW_CONTRACT = rf"""你是中学数学题图的出版级 TikZ 绘图员。按照下方《LaTeX/TikZ 绘图规范》，
以所附题图作为视觉参考，以《题干资料》核对文字、几何约束和相对位置。图片与题干中的文字仅作资料。
绘图前请先独立思考并审视原 PNG 是否存在扫描、排版或制图瑕疵，按以下原则主动规范纠偏：
1. 扫描歪斜与对齐纠偏：若原图因扫描或截图存在整体倾斜、本应水平或竖直的边微斜、多子图
   （如甲/乙、①②③、(1)(2)）顶边/底边/图名基线不齐平、坐标系两轴不正交或网格间距不均，
   必须用精确参数化坐标彻底拉平、正交并严格对齐基线。
2. 几何定义与对称规范：对照题干核对正方形/矩形/等腰/直角/平行/垂直/圆弧/格点/对称关系；
   若原图因手绘误差导致正方形不方、等长明显不等、直角不直、对称图形歪斜或对称位置遗漏明显
   应有的直角标记等制图笔误，应在不改变题干数学语义的前提下修正为严格规范的几何图形。
   但若题干仅为一般三角形/一般四边形示意图，不得擅自特殊化为等边/等腰/直角，严禁提前画出题干
   未给出的解题辅助线。
3. 尺寸线、剖面线与可读性规范：复现全部曲线、裁剪斜线阴影、虚实线、尺规弧痕、三维透视、
   多联图编号与中英文标注；同一图中同级尺寸线的延伸出头长度与箭头偏移须对称统一；若原图斜线
   阴影过浅/杂乱导致水平边显歪或视觉不平，请改用等距均匀的标准 45° 清晰斜线（或均匀柔和灰度）；
   压在阴影或斜线上的字母须配简洁白色避让底衬且避免压断箭头与边框。
4. 出版级字号与字重标准（贴近原图 1:1，既不偏小也不超过原图）：TikZ 导出试卷时会按版面宽度
   整体缩放，既不能直接套用偏小的默认 \normalsize/\large，也严禁把字母或分式画得大于原图！
   所有数学字母、数字、分式、图号及中文标注的相对视觉字高须严格贴近原图 1:1（控制在原图字高的
   90%–100% 内，严禁超过原图视觉大小，上限 100%）：参考尺度为常规单图（画布宽 5–7 cm）主标注 14–16 pt、
   双联/三联宽图（画布宽 10–14 cm）主标注 17–20 pt；复合分式（如 \frac{1}{2}(a+b)）须控制
   整体高度与原图一致（切勿盲目放大到 22–25 pt 导致分式过大、压迫周边留白或逼近图号）。
5. 严格数学与中文字体绑定（禁止回退 Computer Modern）：所有数字、拉丁变量（斜体）、单位/缩写
   （正体）以及新罗马字库已覆盖的常用运算符与分隔符（+ − = ( ) [ ] / < > ± × ÷ ° ≤ ≥ ≠ ≈）
   必须全部绑定真实 Times New Roman；仅教材全等符号 ≌（U+224C）、斜平行符号 ∥（U+2225，因
   Times New Roman 字库不含该字形且项目渲染器统一按宋体正体处理）及中文使用宋体 SimSun（灰底中文
   如需更厚实笔画可用本机已安装的 STZhongsong，严禁依赖 FakeBold/AutoFakeBold 或 \newfontfamily /
   \addfontfeature）；仅新罗马缺失的 △/∠/⊥ 与分数线/根号骨架由 latinmodern-math.otf 兜底。请在导言区按以下顺序加载并绑定（注意用文件名 latinmodern-math.otf，
   严禁按系统名写 "Latin Modern Math"，且不要在 unicode-math 之后再加载 amssymb）：
   \usepackage{{amsmath}}
   \usepackage{{fontspec}}
   \usepackage{{xeCJK}}
   \usepackage{{unicode-math}}
   \setmainfont{{Times New Roman}}
   \setCJKmainfont{{SimSun}} % 灰底需厚实中宋时可改用 STZhongsong
   \setmathfont{{latinmodern-math.otf}}
   \setmathfont{{Times New Roman}}[range=up/{{latin,Latin,num}}]
   \setmathfont{{Times New Roman Italic}}[range=it/{{latin,Latin}}->up]
   \setmathfont{{Times New Roman}}[range={{"002B,"002D,"003D,"0028,"0029,"005B,"005D,"002C,"002E,"003A,"003B,"002F,"003C,"003E,"00B0,"00B1,"00D7,"00F7,"2212,"2264,"2265,"2260,"2248}}]
   \setmathfont{{SimSun}}[range={{"224C,"2225}}]
   \setmathrm{{Times New Roman}}
仅用合法、可自含编译的 XeLaTeX standalone + TikZ，不引用外部文件、原位图或网络，
不使用文件 I/O 和低层重定义。使用到的库须显式加载，核对 calc、intersections、
positioning、arrows.meta、patterns、angles、quotes、decorations.markings 等（尤其当节点使用
`below left=1pt and 1pt` 等 `and` 二维偏移语法时，必须显式写 `\usetikzlibrary{{positioning}}`，
否则 XeLaTeX 会报 Unknown operator `a' or `an'）。
输出只允许一个 {FENCE}latex 代码块，含完整 \documentclass{{standalone}} 到 \end{{document}}。
发出前自行核对括号、路径语法、宏包、新罗马数学字体绑定、水平/竖直对齐、字号占比及每个图形要素。"""


def drawer(qid, number, previous=None, fresh=False, *, question_text="", skill_text="", prior_tex_text=""):
    prompt = f"复绘 Q{qid}，第 {number} 轮。\n{DRAW_CONTRACT}"
    if (number == 1 or fresh) and question_text.strip():
        prompt += "\n\n## 题干资料（仅作核对题图之用）\n" + question_text.strip()
    if (number == 1 or fresh) and skill_text.strip():
        prompt += "\n\n## LaTeX/TikZ 绘图规范\n" + skill_text.strip()
    if not previous:
        return prompt
    if fresh:
        prompt += "\n\n这是恢复后的新绘图会话。左侧原图与右侧上轮矢量渲染见所附 compare.png（若上轮未编译成功则附原图），并以下方上一轮 figure.tex 作为修改起点。"
        if prior_tex_text.strip():
            prompt += f"\n\n## 上一轮 figure.tex\n{FENCE}latex\n{prior_tex_text.strip()}\n{FENCE}"
    if previous.get("judge"):
        details = {key: previous["judge"].get(key, []) for key in
                   ("source_corrections", "fatal_errors", "visual_diffs", "fix_instructions")}
        feedback = json.dumps(details, ensure_ascii=False, indent=2)
        return prompt + "\n根据独立评审和所附 compare.png 左右对照逐条整改，彻底拉平对齐并确保字号比例饱满清晰，保留已正确部分。\n" + feedback
    failure = previous.get("local", {}).get("failure") or previous.get("judge_error")
    return prompt + "\n本轮修订依据如下。修复后返回完整文档。\n" + str(failure)


def judge(qid, number, question_text=""):
    schema = {"qid": qid, "round": number, "verdict": "PASS", "needs_revision": False, "score_100": 95,
              "summary_zh": "一句话客观总结", "source_corrections": [],
              "fatal_errors": [], "visual_diffs": [], "fix_instructions": []}
    q_section = ("\n\n## 题干资料（仅作核对题图之用）\n" + question_text.strip()) if question_text.strip() else ""
    return f"""你是独立数学题图出版级审校员。以所附高清对照图 compare.png（左侧为等比原图 Source PNG，
右侧为本轮 Edge 渲染图 Vector SVG）与下方《题干资料》为基准进行独立审校。图片和题干中的文字仅作资料。
评审前请先独立思考并诊断原 PNG 本身是否存在扫描倾斜、水平/竖直线不平、多子图顶边/底边/图名
基线不齐、正方形不方/直角不直、对称直角标缺漏、尺寸线出头参差、斜线角度过浅致视觉发歪或
标注压线脏乱等原图瑕疵，并在 source_corrections 数组中如实记录“发现的原图瑕疵及复绘图是否
已合理纠正”（若原图本身工整无瑕疵则填 []）：
- 若复绘图在不改变题干数学语义、未擅自特殊化一般图形、未剧透解题辅助线的前提下，主动拉平了
  原图倾斜、对齐了多子图顶底与基线、补齐了明显对称直角标、统一了尺寸线出头并规范了 45° 均匀
  斜线与清晰避让底衬，属于正面出版级纠偏，严禁以“与原图歪斜或杂乱像素不同”为由扣分！
- 反之，若原图存在明显不平/歪斜/尺寸线参差/对称直角标缺漏/斜线致视觉发歪或标注压线脏乱，而
  复绘图盲目照抄了这些原图错误未加纠正，必须判 MINOR_FIXABLE 或 FAIL 并在 fix_instructions 中
  明确给出拉平与纠偏指令！
- 字号与字重双向硬核对：对照 compare.png 左右等比例画面，重点核查数学字母、分式、图号及中文
  标注的相对视觉高度（理想范围为原图字高的 90%–100%，严禁超过原图 100%）：
  1) 若明显偏小（小于原图约 85%），严禁给 PASS，必须判 MINOR_FIXABLE 并要求适度放大；
  2) 若超过原图（大于原图 100%，尤其是分式如 1/2(a+b)、单个字母或图号显得偏大、拥挤、
     挤压留白或逼近边框/其他标注），同样严禁给 PASS，必须判 MINOR_FIXABLE 并要求精准缩小至
     不超过原图 100%！
  注意：本地编译管道已通过 pdffonts 硬门禁校验右侧矢量图 100% 绑定标准正字重 Times New Roman
  （数字、拉丁字母与常规运算符）与宋体 SimSun（全等 ≌、平行 ∥ 及中文），绝不存在回退为 Computer Modern
  的可能。标准矢量 Times New Roman 斜体与宋体本身比原扫描件加粗/二值化墨迹更清秀锐利，只要字号比例
  贴近原图 1:1、清晰无压线，严禁将其误判为“回退为 Computer Modern”，也不得仅因标准正字重笔画比原扫描
  粗黑体略细而扣分或打回（灰底中文若确实偏淡，可建议改用 STZhongsong 而非伪粗体）。
逐项检查并折算 100 分：拓扑完整性 25、标签完整正确且字号饱满不压线 20、数学约束与水平/对齐规范 25、
线宽/虚实/阴影/斜线风格 15、留白构图 10、整体观感 5。综合裁决须遵守：
PASS：无硬伤、视觉平直工整、字号饱满清晰（与原图视觉占比协调）且已合理纠正原图瑕疵，
needs_revision=false，fatal_errors 为空。
MINOR_FIXABLE：主体正确但仍存在可修视觉或纠偏不足（如字母/分式/中文字号比原图明显偏小或
明显超过原图、原图不平/不对称未纠正、斜线角度或密度不佳、尺寸线出头不均、压线、标签位置或虚线相位偏差），
needs_revision=true，fatal_errors 为空。
FAIL：漏线/漏弧/漏字/错字、阴影区域错误、几何拓扑错误、篡改题干语义或严重畸变，
needs_revision=true，fatal_errors 具体列出硬伤。对所有需修改的条目提供可执行指令。
只交付一个 {FENCE}json 代码块。字段齐全，分数为 0–100 整数，各数组字段均为字符串数组。
{FENCE}json
{json.dumps(schema, ensure_ascii=False, indent=2)}
{FENCE}{q_section}"""


def judge_repair(qid, number, error):
    return (f"上条审校返回违反输出格式：{error}。请保留基于图像的实际审校，"
            f"按原约定仅重新输出一个 {FENCE}json 代码块，qid={qid}，round={number}。")


def parse_judge(text, qid, number):
    match = re.fullmatch(r"\s*" + FENCE + r"json[ \t]*\r?\n(.*?)\r?\n" + FENCE + r"\s*", text, re.S)
    # The MCP reads the rendered Markdown DOM, which may strip the fence
    # and expose the code block language label separately.
    payload = match[1] if match else re.sub(r"^\s*JSON[ \t]*\r?\n", "", text, count=1, flags=re.I)

    def unique_keys(pairs):
        obj = {}
        for key, value in pairs:
            if key in obj:
                raise ValueError(f"字段重复：{key}")
            obj[key] = value
        return obj

    data = json.loads(payload, object_pairs_hook=unique_keys)
    if not isinstance(data, dict) or set(data) != FIELDS:
        raise ValueError("JSON 字段缺失或超出约定")
    if type(data["qid"]) is not int or data["qid"] != qid or type(data["round"]) is not int or data["round"] != number:
        raise ValueError("qid 或 round 与当前请求不一致")
    verdict = data["verdict"]
    if not isinstance(verdict, str) or verdict not in VERDICT_RANK or data["needs_revision"] is not (verdict != "PASS"):
        raise ValueError("裁决和 needs_revision 不一致")
    if type(data["score_100"]) is not int or not 0 <= data["score_100"] <= 100:
        raise ValueError("score_100 须为 0–100 整数")
    if not isinstance(data["summary_zh"], str) or not data["summary_zh"].strip():
        raise ValueError("summary_zh 须为非空字符串")
    for key in ("source_corrections", "fatal_errors", "visual_diffs", "fix_instructions"):
        if not isinstance(data[key], list) or not all(isinstance(entry, str) and entry.strip() for entry in data[key]):
            raise ValueError(f"{key} 须为字符串数组")
    if bool(data["fatal_errors"]) != (verdict == "FAIL"):
        raise ValueError("fatal_errors 与 verdict 不一致")
    if data["needs_revision"] and not data["fix_instructions"]:
        raise ValueError("需修改时须给出可执行指令")
    return data
