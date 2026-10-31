"""Source-authoring repair, not a runtime content/layout override.

Only paragraphs explicitly tagged as PDF visual transcription lines are joined.
Preserve all text, formula nodes, image declarations and classroom placement.
"""
from pathlib import Path
from lxml import html, etree
import copy, json, re

ROOT=Path(__file__).resolve().parents[2]
QA=Path(__file__).resolve().parent
WORK=ROOT/'制作/测试-20261030'

def starts_unit(p):
    text=''.join(p.itertext()).lstrip()
    return bool(re.match(r'^(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩]|【|\[(?:阅读|理解|运用))',text))

def join_lines(markup):
    root=html.fragment_fromstring(markup,create_parent='div')
    changed=False
    for parent in list(root.iter()):
        previous=None
        for p in list(parent):
            if p.tag!='p' or 'transcribed-line' not in p.get('class','').split():
                previous=None;continue
            if previous is not None and not starts_unit(p) and not ''.join(previous.itertext()).rstrip().endswith(('.', '。', ';', '；', ':', '：')):
                if p.text:
                    if len(previous):previous[-1].tail=(previous[-1].tail or '')+p.text
                    else:previous.text=(previous.text or '')+p.text
                for child in list(p):previous.append(child)
                previous.tail=(previous.tail or '')+(p.tail or '')
                parent.remove(p);changed=True
            else:previous=p
    if not changed:return markup
    result=''.join(etree.tostring(c,encoding='unicode',method='html') for c in root)
    old=html.fragment_fromstring(markup,create_parent='div')
    new=html.fragment_fromstring(result,create_parent='div')
    assert ''.join(old.itertext())==''.join(new.itertext())
    assert [etree.tostring(n,with_tail=False) for n in old.xpath('.//math')]==[etree.tostring(n,with_tail=False) for n in new.xpath('.//math')]
    return result

changes=[]
for filename in ['manifest.json','manifest-content.json']:
    path=WORK/filename
    if not path.exists():continue
    manifest=json.loads(path.read_text('utf-8-sig'));before=copy.deepcopy(manifest)
    for chapter in manifest['chapters']:
        for lesson in chapter['lessons']:
            for section in lesson['sections']:
                for q in section['questions']:
                    for page in q['pages']:
                        old=page['html'];new=join_lines(old)
                        if old!=new:page['html']=new;changes.append({'file':filename,'id':q['id'],'kind':'visual-lines','before_html':old,'after_html':new})
                    # Two source-checked operation diagrams have a single connected
                    # flow, not independent panels. Width chosen against originals.
                    for spec in q.get('print_layout',{}).get('figures',[]):
                        if spec['id'] in ['test1-q21-p1-fig1','test1-q21-p2-fig1']:
                            old=copy.deepcopy(spec);spec['complexity']='complex';spec['width_mm']=65
                            if old!=spec:changes.append({'file':filename,'id':q['id'],'kind':'chart-readability','before':old,'after':copy.deepcopy(spec)})
                        if spec['id'] in ['test1-q22-p1-fig1','test7-q15-p1-fig1']:
                            old=copy.deepcopy(spec);spec['role']='flowchart';spec['width_mm']=100
                            spec.pop('panel_grid',None)
                            if old!=spec:changes.append({'file':filename,'id':q['id'],'kind':'flowchart','before':old,'after':copy.deepcopy(spec)})
                    # Restore the source table's spanning title and separate time
                    # header; the app already supports colspan and editable cells.
                    if q['id']=='test4-q21':
                        for page in q['pages']:
                            old=page['html']
                            needle='<tr><th>“工业互联网”主题日活动日程表</th><th>1号多功能厅（200座）</th><th>2号多功能厅（100座）</th></tr>'
                            replacement='<tr><th colspan="3">“工业互联网”主题日活动日程表</th></tr><tr><th>时间／地点（座位数）</th><th>1号多功能厅（200座）</th><th>2号多功能厅（100座）</th></tr>'
                            if needle in old:
                                page['html']=old.replace(needle,replacement)
                                changes.append({'file':filename,'id':q['id'],'kind':'table-header','before_html':old,'after_html':page['html']})
    old_q={q['id']:q for c in before['chapters'] for l in c['lessons'] for s in l['sections'] for q in s['questions']}
    for c in manifest['chapters']:
        for l in c['lessons']:
            for s in l['sections']:
                for q in s['questions']:
                    previous=old_q[q['id']]
                    assert q['source_key']==previous['source_key']
                    for p,op in zip(q['pages'],previous['pages']):
                        assert {k:v for k,v in p.items() if k!='html'}=={k:v for k,v in op.items() if k!='html'}
    path.write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf-8')
(QA/'source-changes.json').write_text(json.dumps(changes,ensure_ascii=False,indent=2),encoding='utf-8')
print('Changes:',len(changes),'questions:',len({c['id'] for c in changes}))
