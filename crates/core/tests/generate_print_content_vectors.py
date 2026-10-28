"""Small print-only oracle; backend.exports has no storage initialization.

Never imports backend.main/storage and never opens a workspace or asset file.
"""
import argparse
import json
from pathlib import Path
import sys

ROOT=Path(__file__).resolve().parents[3]
sys.path.insert(0,str(ROOT))
from backend.print_content import normalize_print_html,_join_print_pages

sources=[
    ('<div class="slide-head">课堂题头</div><div class="qtext"><p>填入 ___，<span class="blank">＿＿＿</span>。</p><math><mfrac><mi>x</mi><mtext>　 </mtext></mfrac></math></div>',None),
    ('<p><span>（本小题满分</span><b>8</b><span>分）</span>正文（本小题2分）</p>',8),
    ('<p>A. <math><mfrac><mi>x</mi><mn>2</mn></mfrac></math> B．第二项 C、第三项 D.第四项</p>',None),
    ('<p><math><mo>（</mo><mi>A</mi><mo>）</mo><mi>a</mi><mo>(</mo><mi>B</mi><mo>)</mo><mi>b</mi><mo>（</mo><mi>C</mi><mo>）</mo><mi>c</mi><mo>(</mo><mi>D</mi><mo>)</mo><mi>d</mi></math></p>',None),
    ('<p>参见教材 <math><mi>P</mi><mn>117</mn></math>；点<math><msub><mi>P</mi><mn>117</mn></msub></math>，p. 20–21。</p>',None),
    ('<p>计算：<math><mo>（</mo><mn>1</mn><mo>）</mo><mfrac><mi>x</mi><mn>2</mn></mfrac><mo>；</mo><mo>（</mo><mn>2</mn><mo>）</mo><msqrt><mn>2</mn></msqrt></math></p>',None),
    ('<math><mi data-math-role="variable">x</mi><mo>＋</mo><mi>y</mi><mo>－</mo><mn>2</mn><mo>＝</mo><mn>0</mn><span class="blank" width="3em">___</span></math>',None),
    ('<div class="graphic-label-row"><div><span class="item-label">A.</span>甲</div><div><span class="item-label">B.</span>乙</div></div><div class="figure-group option-figure"><img src="/assets/a.png"><div class="figure-caption">A.</div></div><div class="figure-group option-figure"><img src="/assets/b.png"></div>',None),
]
joined=[
    [{'id':'first','html':'<p>公共条件</p><p>（1）求值。</p><img src="/assets/a.png">'},{'id':'second','html':'<p>公共条件</p><p>（2）说明。</p><img src="/assets/a.png">'}],
    [{'id':'first','html':'<p>条件</p><div class="figure-group"><img src="/assets/a.png"><div class="figure-caption">图一</div></div>'},{'id':'second','html':'<p>在上一页的条件下，继续。</p><div class="figure-group"><img src="/assets/a.png"><div class="figure-caption">图一</div></div>'}],
]
data={'normalization':[{'source':s,'score':score,'expected':normalize_print_html(s,score)}for s,score in sources],'joined':[{'pages':pages,'expected':_join_print_pages(pages)}for pages in joined]}
target=Path(__file__).with_name('fixtures')/'python-print-content.json'
serialized=json.dumps(data,ensure_ascii=False,indent=2)+'\n'
parser=argparse.ArgumentParser();parser.add_argument('--check',action='store_true');args=parser.parse_args()
if args.check:
    if target.read_text(encoding='utf-8')!=serialized:raise SystemExit('print vectors differ')
else:target.write_text(serialized,encoding='utf-8')
print('print normalization 8 + continuation 2 fixed cases; no workspace read or written')
