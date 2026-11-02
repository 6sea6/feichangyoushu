from pathlib import Path
from lxml import html as H
import sqlite3,json,hashlib,shutil,re
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
def write(name,value): (Q/name).write_text(json.dumps(value,ensure_ascii=False,indent=2),'utf-8')
with sqlite3.connect(LIVE.joinpath('bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)as source:
 with sqlite3.connect(Q/'baseline.sqlite3')as target:source.backup(target)
 records=dict(source.execute('select id,payload from questions order by id'))
before=json.loads(records[1408]);before['id']=1408;assert before['source_key']=='course:g7-tests-20261030:test4-q21'and before['revision']==2
write('question.before.json',before)
pages=json.loads(json.dumps(before['pages']));root=H.fragment_fromstring(pages[0]['html'],create_parent='div')
form=next(p for p in root.xpath('.//p')if '学生研学意向调查问卷' in p.text_content());assert not form.xpath('ancestor::table')
form_text=H.tostring(form,encoding='unicode');assert form_text.count('□')==6
# Preserve the questionnaire's content and restore its one-cell frame and option line.
form_text=form_text.replace('）.A.','）.<br>A.');assert '<br>'in form_text
table=H.fragment_fromstring('<table><tbody><tr><td>'+form_text+'</td></tr></tbody></table>')
form.getparent().replace(form,table)
groups=root.xpath('.//div[contains(concat(" ",normalize-space(@class)," ")," figure-group ")]');assert len(groups)==1
figure=groups[0];figure.set('class','figure-group anchored-figure');figure.set('data-figure-id','test4-q21-p1-fig1')
figure.getparent().remove(figure)
stage=next(p for p in root.xpath('.//p')if p.text_content().startswith('【整理数据】'));stage.addnext(figure)
pages[0]['html']=''.join(H.tostring(c,encoding='unicode')for c in root)
assert pages[1]==before['pages'][1]
write('question.patch.json',{'id':before['id'],'source_key':before['source_key'],'expected_revision':before['revision'],'changes':{'pages':pages,'reviewed':before.get('reviewed'),'answer_reviewed':before.get('answer_reviewed')}})
stale=json.loads((Q/'question.patch.json').read_text('utf-8'));stale['expected_revision']=before['revision']-1;write('question.stale.json',stale)
shutil.copy2(r'D:/实验/wen/目前/初一年级数学学科期末模拟集中练习.docx',Q/'before.docx')
workspace=Q/'workspace';workspace.mkdir();shutil.copy2(Q/'baseline.sqlite3',workspace/'bank.sqlite3')
paper=[dict(json.loads(v),id=k)for k,v in records.items()if json.loads(v).get('source_key','').startswith('course:g7-tests-20261030:test4-q')]
paper.sort(key=lambda q:int(q['source_key'].rsplit('q',1)[1]));assert len(paper)==25
sources=set(re.findall(r'/assets/([a-zA-Z0-9_.-]+)',json.dumps(paper)))
for base in [Q/'assets',workspace/'assets']:
 base.mkdir()
 for name in sources:shutil.copy2(LIVE/'assets'/name,base/name)
write('paper-ids.json',[q['id']for q in paper])
files=list((LIVE/'assets').glob('*'))+list((ROOT/'qa/print-rules-20261030').glob('*.zip'))+[Path(r'D:/实验/wen/样例/初一年级数学学科期末模拟集中练习.pdf'),Path(r'D:/实验/wen/目前/初一年级数学学科期末模拟集中练习.docx')]
write('protected.json',{str(p):hashlib.sha256(p.read_bytes()).hexdigest()for p in files if p.is_file()})
request={'source':{'kind':'catalog','question_ids':[q['id']for q in paper]},'format':'docx','teacher':False,'title':'期末模拟-材料图表修正'}
write('cases.json',[{'name':'paper','workspace':str(workspace),'request':request,'fit_pages':True}])
requests=[]
for kind in ['catalog','basket']:
 for fmt in ['docx','pdf']:
  req=json.loads(json.dumps(request));req['format']=fmt
  case={'name':kind+'-'+fmt,'workspace':str(workspace),'request':req}
  if kind=='basket':
   req['source']={'kind':'basket','basket_id':0};req['title']='材料插图与问卷-重点复核';case['basket_question_ids']=[before['id']]
  requests.append(case)
write('requests.json',requests)
print(json.dumps({'questions':len(records),'paper_ids':[q['id']for q in paper],'asset_files':len(sources),'revision':before['revision'],'protected_files':len(files)},ensure_ascii=False))
