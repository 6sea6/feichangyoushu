from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import json,hashlib,re,pdfplumber,logging
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
def load(path):
 with ZipFile(path)as z:return E.fromstring(z.read('word/document.xml')),{p:hashlib.sha256(z.read(p)).hexdigest()for p in z.namelist()if p.startswith('word/media/')}
text=lambda n:''.join(n.xpath('.//w:t/text()',namespaces=N))
a,media0=load(Q/'before.docx');b,media1=load(Q/'service-exports/catalog-docx.docx');assert media0==media1 and len(media1)==9
def bounds(root):
 body=root.find('w:body',N)
 return body,next(i for i,x in enumerate(body)if re.match(r'^21[.]',text(x))),next(i for i,x in enumerate(body)if re.match(r'^22[.]',text(x)))
ba,sa,ea=bounds(a);bb,sb,eb=bounds(b)
old,new=list(ba)[sa:ea],list(bb)[sb:eb]
assert [x.attrib for n in old for x in n.xpath('.//wp:extent',namespaces=N)]==[x.attrib for n in new for x in n.xpath('.//wp:extent',namespaces=N)]==[{'cx':'2957490','cy':'1584000'}]
survey=next(n for n in new if n.tag==E.QName(N['w'],'tbl')and '调查问卷'in text(n))
assert len(survey.xpath('./w:tr',namespaces=N))==len(survey.xpath('./w:tr/w:tc',namespaces=N))==1
assert survey.xpath('./w:tblPr/w:tblBorders/w:top/@w:val',namespaces=N)==['single']
assert survey.xpath('./w:tblPr/w:tblBorders/w:bottom/@w:val',namespaces=N)==['single']
assert not survey.xpath('.//w:shd[not(@w:fill="FFFFFF") and not(@w:fill="auto")]',namespaces=N)
assert text(survey).count('□')==6 and all(s in text(survey)for s in ['A.数字孪生','B.人工智能','C.应用5G','D.工业机器人','E.区块链'])
figure=next(n for n in new if n.xpath('.//wp:extent',namespaces=N));assert figure.tag==E.QName(N['w'],'tbl')
assert figure.xpath('./w:tblPr/w:tblW/@w:w',namespaces=N)==['4714']
for body,seq in [(ba,old),(bb,new)]:
 for n in seq:body.remove(n)
for root in [a,b]:
 for t in root.xpath('/w:document/w:body/w:p[1]//w:t',namespaces=N):t.text='TITLE'
assert E.tostring(a,method='c14n')==E.tostring(b,method='c14n'),'Unexpected Word change outside feedback question'
native={}
for name,num in [('catalog',5),('basket',1)]:
 with pdfplumber.open(Q/f'service-exports/{name}-pdf.pdf')as pdf:
  assert len(pdf.pages)==num
  page=next(p for p in pdf.pages if '筹备'in(p.extract_text()or''))
  chars=page.chars
  stages={word:next(w['top']for w in page.extract_words()if word in w['text'])for word in ['【收集数据】','【整理数据】','【分析数据】']}
  images=[i for i in page.images if i['top']>stages['【整理数据】']and i['bottom']<stages['【分析数据】']];assert len(images)==1
  image=images[0];assert abs(image['x0']-17.5*72/25.4)<5
  # Chromium's CSS-pixel/page-box rounding permits about one 96-dpi pixel.
  assert abs((image['x1']-image['x0'])*25.4/72-82.1525)<.35,(name,image['x0'],image['x1'],(image['x1']-image['x0'])*25.4/72)
  native[name]={'pages':len(pdf.pages),'material_page':page.page_number,'image_left_mm':image['x0']*25.4/72,'image_width_mm':(image['x1']-image['x0'])*25.4/72,'reading_order':'收集数据 → 单格问卷 → 整理数据 → 左侧统计图 → 分析数据 → 做出决策 → 日程表'}
assert json.loads((Q/'database-change-tables.json').read_text('utf-8'))==['questions','workspace_meta']
wps={}
for name,expected in [('catalog',5),('basket',1)]:
 with pdfplumber.open(Q/f'wps-{name}.pdf')as pdf:
  assert len(pdf.pages)==expected
  page=next(p for p in pdf.pages if '筹备'in(p.extract_text()or''))
  stages={word:next(w['top']for w in page.extract_words()if word in w['text'])for word in ['【收集数据】','【整理数据】','【分析数据】']}
  image=next(i for i in page.images if stages['【整理数据】']<i['top']and i['bottom']<stages['【分析数据】'])
  assert abs(image['x0']*25.4/72-18.5)<.1 and abs(image['width']*25.4/72-82.1525)<.1
  assert 'E.区块链'in(page.extract_text()or'')
  last_page=next(p for p in pdf.pages if '设备检修'in(p.extract_text()or''))
  assert '活动日程表'in(last_page.extract_text()or'')
  if name=='catalog':assert last_page.page_number==4 and '1号多功能厅'in(last_page.extract_text()or'')
  wps[name]={'pages':len(pdf.pages),'material_page':page.page_number,'image_left_mm':image['x0']*25.4/72,'image_width_mm':image['width']*25.4/72,'timetable_last_row_and_caption_page':last_page.page_number,'visual_review':'survey frame, five options, chart alignment, reading order, repeated header and caption passed'}
report={'status':'passed','native_pdf':native,'wps_pdf':wps,'docx':{'media_unchanged':9,'image_size_unchanged_mm':[82.1525,44],'other_questions_structurally_identical':True,'survey_frame':'one editable cell, white background, black border','wps_visual':'user exported both files; inspected catalog pages 3 and 4 and basket page 1'},'database':{'changed_question_records':1,'other_records_unchanged':1486,'changed_tables':['questions','workspace_meta'],'backup':'live-before.sqlite3'},'unverified':'Microsoft Word rendering','source_root_cause':'Questionnaire frame and material insertion missing in earliest retained transcription manifest, before DOCX conversion.'}
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False,indent=2))
