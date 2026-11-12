"""Reviewed classroom authoring data; never writes the question library."""
import copy
import json
from pathlib import Path
from bs4 import BeautifulSoup

OUT=Path(__file__).resolve().parent/'revised'
plan=json.loads((OUT/'maintenance-plan.json').read_text('utf8'))
preview=json.loads((OUT/'preview-report.json').read_text('utf8'))
questions={q['id']:q for q in preview['questions']}

def parts(qid):
    page=questions[qid]['pages'][0]
    soup=BeautifulSoup(page['html'],'html.parser')
    return page['id'],list(soup.select_one('.qtext').children),soup.select('.figure-group')

def context(p):
    p=copy.deepcopy(p)
    p['class']=list(set(p.get('class',[])+['continuation-context']))
    return p

def page(pid,paragraphs,figures):
    return {'id':pid,'html':'<div class="qtext">'+''.join(map(str,paragraphs))+'</div>'+''.join(map(str,figures))}

for item in plan['questions']:
    qid=item['patch']['id']
    if qid not in {1361,1387,1437,1487,1495,1509}:continue
    pid,p,fig=parts(qid)
    if qid==1361:
        pages=[page(pid,p[:2],fig[:1]),page(pid+'-continued', [context(p[0]),*p[2:]],fig[1:])]
    elif qid==1387:
        pages=[page(pid,p[:2],fig[:1]),page(pid+'-continued-2',[context(p[0]),p[2]],fig[:1]),page(pid+'-continued-3',[context(p[0]),p[3]],fig[1:])]
    elif qid==1437:
        pages=[page(pid,p[:3],fig[:1]),page(pid+'-continued',[context(p[0]),context(p[2]),p[3]],fig[1:])]
    elif qid==1509:
        pages=[page(pid,p[:3],fig[:1]),page(pid+'-continued',p[3:],fig[1:])]
    elif qid==1495:
        soup=BeautifulSoup('<div class="options auto-options cols4"></div>','html.parser')
        options=soup.div
        for option in p[1:]:options.append(copy.deepcopy(option))
        pages=[page(pid,[p[0],options],fig)]
    else:
        # Split at a complete natural sentence/clause, retaining exact MathML.
        html=str(p[1]);before,after=html.split('可以发现这些点',1)
        first=BeautifulSoup(before+'</p>','html.parser').p
        second=BeautifulSoup('<p>可以发现这些点'+after,'html.parser').p
        pages=[page(pid,[p[0],first],[]),page(pid+'-continued',[second],fig),*questions[qid]['pages'][1:]]
    item['patch']['changes']['classroom_pages']=pages

(OUT/'maintenance-plan-classroom.json').write_text(json.dumps(plan,ensure_ascii=False,indent=2),'utf8')
print('Prepared classroom pagination for 6 questions; live library unchanged.')
