from pathlib import Path
import sqlite3,json,re,shutil
Q=Path(__file__).resolve().parent;C=Q/'choice-case';C.mkdir(exist_ok=True);w=C/'workspace';w.mkdir(exist_ok=True)
if not (w/'bank.sqlite3').exists():shutil.copy2(Q/'baseline.sqlite3',w/'bank.sqlite3')
paper=json.loads((Q/'paper-before.json').read_text('utf8'));src=re.search(r'/assets/[a-zA-Z0-9_.-]+',paper[13]['stem_html']).group(0);name=src.rsplit('/',1)[1]
for folder in [C/'assets',w/'assets']:
 folder.mkdir(exist_ok=True);shutil.copy2(Q/'assets'/name,folder/name)
ids=[]
# Synthetic fixture content is seeded only in this disposable copy. Export
# still goes through Workspace.export_input and the normal basket service.
with sqlite3.connect(w/'bank.sqlite3')as c:
 for i,original in enumerate(paper[:4]):
  q=json.loads(json.dumps(original));id=q.pop('id');ids.append(id)
  p=f'<p>根据完整条件选择正确结果{chr(65+i)}.</p><div class="options"><div>A.1</div><div>B.2</div><div>C.3</div><div>D.4</div></div>'
  if i==1:p+=f'<div class="figure-group" data-figure-id="base"><img src="{src}"></div>'
  if i==3:p+='<p>二、填空题</p>'
  q.update(stem_html=p,pages=[{'id':f'fixture-{i}','html':p}],body_edited=True,question_type='选择题',section='合成验收',lesson='选择题图带收尾',answer_html='',answer_reviewed=False,print_layout={'figures':[{'id':'base','role':'diagram','complexity':'standard','width_mm':70}]}if i==1 else None)
  c.execute('update questions set payload=? where id=?',(json.dumps(q,ensure_ascii=False),id))
reqs=[]
for fmt in ['docx','pdf']:
 reqs.append({'name':'choice-'+fmt,'workspace':str(w),'basket_question_ids':ids,'request':{'source':{'kind':'basket','basket_id':0},'format':fmt,'teacher':False,'title':'选择题-图带尾部通用验收'}})
(C/'requests.json').write_text(json.dumps(reqs,ensure_ascii=False,indent=2),'utf8');(C/'fixture-ids.json').write_text(json.dumps(ids),'utf8')
print('Synthetic choice fixture seeded in isolated copy only:',ids)
