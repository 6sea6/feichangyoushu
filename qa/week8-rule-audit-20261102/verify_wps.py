from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import pdfplumber,json,re,logging
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent
ns={'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
def check(pdf,word,pages):
 with ZipFile(word)as z:
  root=E.fromstring(z.read('word/document.xml'));sizes=[(int(e.get('cx'))/36000,int(e.get('cy'))/36000)for e in root.xpath('//wp:extent',namespaces=ns)]
 with pdfplumber.open(pdf)as d:
  assert len(d.pages)==pages
  texts=[re.sub(r'\s','',p.extract_text()or'')for p in d.pages]
  images=[{'page':i+1,'width_mm':(im['x1']-im['x0'])*25.4/72,'height_mm':(im['bottom']-im['top'])*25.4/72,'left_mm':im['x0']*25.4/72,'right_mm':im['x1']*25.4/72,'top_mm':im['top']*25.4/72,'bottom_mm':im['bottom']*25.4/72}for i,p in enumerate(d.pages)for im in p.images]
 assert len(images)==len(sizes),(len(images),len(sizes))
 errors=[]
 for im in images:
  best=min(sizes,key=lambda s:abs(s[0]-im['width_mm'])+abs(s[1]-im['height_mm']));err=max(abs(best[0]-im['width_mm']),abs(best[1]-im['height_mm']));assert err<.15,err;sizes.remove(best);errors.append(err)
 return {'pages':pages,'visually_reviewed_pages':list(range(1,pages+1)),'images':images,'max_image_dimension_error_mm':max(errors),'text':texts}
w=check(Q/'wps-week8.pdf',Q/'交付/第8周-图组宽度修正.docx',4)
# WPS math/text runs can be interleaved by PDF extraction. Body completeness
# is checked against DOCX above and the rendered page, captions locate this row.
assert all(s in w['text'][0]for s in ['第5题','第6题']);assert w['text'][1].startswith('10.')
row=[im for im in w['images']if im['page']==1];assert len(row)==2
centers=[(im['top_mm']+im['bottom_mm'])/2 for im in row];assert abs(centers[0]-centers[1])<.15
with pdfplumber.open(Q/'wps-week8.pdf')as d:
 a=d.pages[0].search(r'第\s*5\s*题')[0];b=d.pages[0].search(r'第\s*6\s*题')[0]
 assert abs(a['top']-b['top'])<.5
w['q5_q6_picture_centers_mm']=centers;w['q5_q6_caption_vertical_difference_mm']=abs(a['top']-b['top'])*25.4/72
w['group_horizontal_alignment']={'left_blank_mm':min(im['left_mm']for im in row)-17.5,'right_blank_mm':192.5-max(im['right_mm']for im in row),'canvas_group_center_offset_mm':(min(im['left_mm']for im in row)+max(im['right_mm']for im in row))/2-105,'limitation':'Each picture is centered in its allocated logical area. The combined picture bounds are not centered in the body; no further alignment change was requested in the inspection question.'}
g=check(Q/'wps-grid.pdf',Q/'交付/期末模拟-网格25与15.docx',5)
assert '9.现有一段旧围墙'in g['text'][0]and'第9题'in g['text'][0];assert all(label in g['text'][0].split('9.现有一段旧围墙')[1]for label in ['A.','B.','C.','D.']);assert g['text'][1].startswith('10.')
g['q3_actual_dimensions_mm']=[g['images'][0]['width_mm'],g['images'][0]['height_mm']];assert abs(g['q3_actual_dimensions_mm'][0]-47.5)<.15
result={'status':'passed within inspected scope','week8':w,'grid':g,'scope':'User-rendered WPS PDFs; all 9 pages visually inspected; Microsoft Word was not tested.'}
(Q/'wps-verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8')
for path,key,value in [(Q/'verification.json','wps_rendering',w),(Q.parent/'grid-size-25-15-20261102/verification.json','word_actual_render',g)]:
 v=json.loads(path.read_text('utf-8'));v[key]=value;path.write_text(json.dumps(v,ensure_ascii=False,indent=2),'utf-8')
for path,old,new in [
 (Q/'README.md','实际WPS渲染尚待用户转换交付Word。当前DOCX仅完成结构与尺寸核查，不能表述为Word视觉验收通过；Microsoft Word未测试。','用户已用WPS转换两份交付Word，全部9页已实际查看。第8周4页，第5/6题图片同排、竖直居中，图注同线且与图片同页；期末模拟5页，第3题网格尺寸正确，第9题完整题干、四选项、图及图注仍在第一页。各图片实际尺寸与DOCX误差小于0.15mm。受检范围通过，Microsoft Word未测试。详见wps-verification.json。'),
 (Q.parent/'grid-size-25-15-20261102/README.md','Word当前只完成结构尺寸检查，尚待用户用WPS转换后实际核对，不宣称Word视觉验收通过。','用户已用WPS转换交付整卷，实际查看全部5页：第3题打印宽度约47.5mm，大题尺寸保持，第9题完整内容仍在第一页。图片尺寸与DOCX误差小于0.15mm，图注和分页在受检范围通过；Microsoft Word未测试。详见相邻week8-rule-audit-20261102/wps-verification.json。')]:
 s=path.read_text('utf-8');assert old in s;path.write_text(s.replace(old,new),'utf-8')
print('WPS verified:',{k:{'pages':v['pages'],'max_size_error_mm':v['max_image_dimension_error_mm']}for k,v in [('week8',w),('grid',g)]});print('Grid q3 actual',g['q3_actual_dimensions_mm']);print('Picture centers',centers,'caption vertical difference mm',w['q5_q6_caption_vertical_difference_mm'])
