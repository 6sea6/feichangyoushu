"""Development-only old Python oracle. Reads no workspace question database."""
import hashlib,json,sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[5]))
from backend.exports import Node,TreeParser
from backend.print_content import serialize_print_node
from backend.math_structure import normalize_math_groups
from backend.calculation_layout import normalize_numbered_exercises
from backend.figure_layout import resolve_print_size,figure_caption,graphic_option_columns,size_figures
from backend.answer_space import figure_rows_mm
from backend import exports,answer_space,calculation_layout

def tree(node):
    if isinstance(node,str):return node
    return dict(tag=node.tag,attrs=list(node.attrs.items()),children=[tree(child) for child in node.children])

sources=['<p>a &amp; b &unknown; &#x3b1; &#13;</p>','<p class="first" id="a" class="last" disabled>x<br/>y</p>','<p>a<div>b</p>c</div>','<math xmlns="x"><m:mi/><mi>x</mi></math>','<p>A<!--comment-->B</p>','<script>a<b && c</script><style>x>y</style>','<DIV a=one a=two b=\'&copy\'>X</DIV>','<?xml version="1.0"?><p>q</p>','<p>literal < unknown &copy text</p>','<math><mfrac><mi>x</mi><mn>2</mn></mfrac></math>']
sources += ['<p\r\nclass="a\r\nb">a\r\nb</p>','<p title="&notit; &copyx;">&#x80; &apos;</p>','<script>a\r\n&copy;</script>','<script>unfinished','<math><mo>&InvisibleTimes;</mo></math>','<p a="quoted > text" a disabled>body</p>']
math=['<math><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>1</mn><msup><mo>)</mo><mn>2</mn></msup></mrow></math>','<p>(x+1)<sup>2</sup></p>','<math><mo>[</mo><mi>x</mi><msup><mo>)</mo><mn>2</mn></msup></math>','<math><mo>[</mo><mo>(</mo><mi>x</mi><msub><mo>)</mo><mi>i</mi></msub><msubsup><mo>]</mo><mi>j</mi><mn>2</mn></msubsup></math>','<math><mfrac><mo>(</mo><msup><mo>)</mo><mn>2</mn></msup></mfrac></math>']
calculations=['<p>计算：</p><p>(1)x+y；(2)x-y；</p>','<p>化简：(1)x；(2)y；(3)z</p>','<p>求证：</p><p>（1）证明三角形全等；</p><p>（2）求面积。</p>','<p>(1)+(2)</p>','<p>计算：</p><p>(1)x；(3)y</p>','<p>计算：</p><p>(1)<math><mfrac><mi>x</mi><mi>y</mi></mfrac></math>；(2)<math><msup><mi>x</mi><mn>2</mn></msup></math></p>','<div class="options"><p>计算：(1)x；(2)y</p></div>','<p>计算：</p><p><math><mrow><mo>(</mo></mrow></math> <math><mn>1</mn><mo>)</mo><mi>x</mi></math>；</p>\n<p>(2)y；</p>']
sizes=[]
for kind in ['选择题','解答题']:
 for role in ['diagram','grid','composite','flowchart','option']:
  for pixels in [(640,480),(80,600),(1600,150)]:
   for complexity,width,panels in [(None,None,None),('simple',None,None),('complex',None,(2,3)),('standard',120,None)]:
    case=dict(pixels=pixels,kind=kind,role=role,complexity=complexity,width_mm=width,panels=panels)
    try:case['expected']=resolve_print_size(pixels,kind,role,complexity,width,dict(rows=panels[0],columns=panels[1])if panels else None)
    except Exception as error:case['error']=str(error)
    sizes.append(case)
for pixels,complexity,width in [((0,20),None,None),((-1,20),None,None),((20,20),'bad',None),((20,20),None,-1),((1,1),None,0.0000035),((1,1),None,0.0000045)]:
 case=dict(pixels=pixels,kind='解答题',role='diagram',complexity=complexity,width_mm=width,panels=None)
 try:case['expected']=resolve_print_size(pixels,'解答题','diagram',complexity,width)
 except Exception as error:case['error']=str(error)
 sizes.append(case)
data=dict(trees=[dict(source=source,tree=tree(TreeParser(source).root),serialized=serialize_print_node(TreeParser(source).root))for source in sources],math=[dict(source=source,expected=normalize_math_groups(source))for source in math],calculations=[],sizes=sizes)
for source in calculations:
 root=TreeParser(source).root;normalize_numbered_exercises(root);data['calculations'].append(dict(source=source,expected=serialize_print_node(root)))
# Explicit deterministic physical measurements, independent of installed fonts.
answer_space._character_width=lambda ch:(8 if '\u3400'<=ch<='\u9fff' else 4)*answer_space.PT_MM
exports._math_image=lambda node,size=54:(None,(len(node.text())*16,54))
image_sizes={'/assets/wide':(200,100),'/assets/tall':(100,300),'/assets/square':(100,100)}
def raster(source,_directory):
 if source not in image_sizes:raise ValueError('missing synthetic image')
 return None,image_sizes[source]
exports._raster_image=raster
measurements=['<p>abc def</p>','<p>中文 ab<br>cd</p>','lead<div><p>next</p></div>tail','<p>x<math><mfrac><mi>x</mi><mn>2</mn></mfrac></math>y</p>','<p><span class="fraction"><span>x</span><span>2</span></span></p>','<p>a<span class="blank" data-blank-width-mm="22">___</span>b</p>','<table><tr><td>x</td></tr></table>','<div class="options"><p>a</p><p>bb</p><p>ccc</p><p>dddd</p></div>','<div class="options cols1"><p>abcdefghij</p><p>klmnop</p></div>','<div class="figure-caption">invisible</div>','<p><img src="/assets/wide"></p>']
data['measurements']=[dict(source=source,width=width,height=answer_space.text_height_mm(TreeParser(source).root,width),natural=answer_space.natural_text_widths_mm(TreeParser(source).root))for source in measurements for width in [14,35,175]]
fig=lambda src,width=38:f'<div class="figure-group" data-print-width-mm="{width}"><img src="{src}"></div>'
spaces=[fig('/assets/wide'),fig('/assets/tall'),fig('/assets/missing'),'<p>inline<img src="/assets/tall"></p>',f'<div class="options">{fig("/assets/tall")}</div>',fig('/assets/wide')+fig('/assets/square'),'<img src="/assets/wide" data-print-width-mm="38">  <img src="/assets/square" data-print-width-mm="38">',f'<div class="print-layout-side"><div class="print-text"><p>short prose</p></div>{fig("/assets/tall",38)}</div>',f'<div class="print-layout-side"><div class="print-text"><table><tr><td>unknown</td></tr></table></div>{fig("/assets/tall",38)}</div>',f'<div class="source-panel">{fig("/assets/tall")}</div>']
data['answer_space']=[dict(pages=[source],target=target,expected=answer_space.answer_space_measurement([dict(html=source)],Path('.'),target))for source in spaces for target in [0,3,12]]
data['figure_rows']=[]
for values,width in [([],175),([(30,20)]*5,175),([(40,10),(40,20),(40,30)],84),([(85.5,20),(85.5,30)],175),([(176,1)],175)]:
 case=dict(sizes=values,width=width)
 try:case['expected']=figure_rows_mm(values,width)
 except Exception as error:case['error']=str(error)
 data['figure_rows'].append(case)
data['configured_calculations']=[]
for source in calculations[:2]+['<p>计算：</p><p>(1)x<span class="blank"></span>；(2)y<span class="blank"></span></p>']:
 for lines in [0,3]:
  root=TreeParser(source).root;normalize_numbered_exercises(root);pages=[dict(html=serialize_print_node(root))]
  tail=calculation_layout.configure_calculations(pages,lines);data['configured_calculations'].append(dict(source=source,lines=lines,expected=pages[0]['html'],tail=tail))
data['sized_figures']=[]
for source in [fig('/assets/wide'),fig('/assets/tall'),fig('/assets/missing'),'<div class="graphic-options">'+fig('/assets/wide')+fig('/assets/tall')+'</div>',f'<div class="source-panel">{fig("/assets/tall")}</div>']:
 for kind in ['选择题','解答题']:
  pages=[dict(html=source)];size_figures(pages,kind,7,Path('.'));data['sized_figures'].append(dict(source=source,kind=kind,expected=pages[0]['html']))
data['source_sha256']={name:hashlib.sha256((Path(__file__).resolve().parents[5]/'backend'/name).read_bytes()).hexdigest()for name in ['exports.py','math_structure.py','calculation_layout.py','figure_layout.py','answer_space.py']}
from backend.figure_layout import layout_question_figures,layout_solution_text_priority
data['figure_flow']=[]
flow_sources=[('<p>短正文</p>'+fig('/assets/wide')+fig('/assets/square'),{}),
 ('<p>长正文'+('几何关系与已知条件'*8)+'</p>'+fig('/assets/tall')+fig('/assets/wide'),{}),
 ('<p>选出正确结果</p><div class="options"><p>A.甲</p><p>B.乙</p><p>C.丙</p><p>D.丁</p></div>'+fig('/assets/wide')+fig('/assets/square'),{'figure_flow':'options-right'}),
 ('<p>正文</p>'+fig('/assets/wide')+fig('/assets/tall'),{'figure_flow':'row'}),
 ('<p>短正文</p>'+fig('/assets/square'),{}),
 ('<table><tr><td>未知文字几何</td></tr></table>'+fig('/assets/wide')+fig('/assets/square'),{}),
 ('<p>正文</p>'+fig('/assets/missing')+fig('/assets/square'),{})]
for source,plan in flow_sources:
 for kind in ['选择题','解答题']:
  question={'question_type':kind,'type':kind,'print_layout':plan,'score':8}
  pages=[dict(html=source)];layout_question_figures(pages,question,Path('.'),7);layout_solution_text_priority(pages,question,Path('.'),7)
  data['figure_flow'].append(dict(source=source,question=question,expected=pages[0]['html']))
from backend.figure_layout import arrange_figure_rows
short=lambda i,html=None,kind='选择题',mode='auto':dict(id=i,source_key='synthetic:'+str(i),question_type=kind,pages=[dict(id='p'+str(i),html=html if html is not None else '<p>条件</p>'+fig('/assets/wide'))],answer_space=0,print_layout=dict(figure_flow=mode))
rows_cases=[[short(i)for i in range(5)],
 [short(0),short(1,'<p>无图填空</p>','填空题'),short(2),short(3,'<p>大题边界</p>','解答题'),short(4)],
 [short(0,mode='question-right'),short(1,mode='row'),short(2,'<p>行内受保护图片<img src="/assets/wide"></p>')]]
data['short_figure_rows']=[dict(questions=questions,teacher=teacher,expected=arrange_figure_rows(questions,teacher))for questions in rows_cases for teacher in [False,True]]
Path(__file__).with_name('legacy_rules.json').write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
print('fixed legacy tree/math/calculation/geometry vectors',len(sizes))
