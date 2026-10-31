"""Capture a source-confirmed insertion point; preserve text and approved assets."""
from pathlib import Path
from lxml import html,etree
import copy,json,hashlib,sys
sys.stdout.reconfigure(encoding='utf-8')
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent;WORK=ROOT/'制作/测试-20261030'
mode=sys.argv[1] if len(sys.argv)>1 else 'repair'
if mode=='repair':
    changes=[]
    active=json.loads((WORK/'manifest.json').read_text('utf-8-sig'))
    reference=next(q for c in active['chapters'] for l in c['lessons'] for s in l['sections'] for q in s['questions'] if q['source_key']=='course:g7-tests-20261030:test2-q22')
    for filename in ['manifest.json','manifest-content.json']:
        path=WORK/filename;m=json.loads(path.read_text('utf-8-sig'))
        snapshot=QA/(filename+'.before.json')
        if not snapshot.exists():snapshot.write_text(json.dumps(m,ensure_ascii=False,indent=2),'utf-8')
        original=json.loads(snapshot.read_text('utf-8'))
        for c in m['chapters']:
            for lesson in c['lessons']:
                for section in lesson['sections']:
                    for q in section['questions']:
                        if q['source_key']!='course:g7-tests-20261030:test2-q22':continue
                        page=q['pages'][0];before=copy.deepcopy(next(x for c in original['chapters'] for l in c['lessons'] for s in l['sections'] for x in s['questions'] if x['source_key']==q['source_key'])['pages'][0])
                        if not page['figures']:
                            page['figures']=copy.deepcopy(reference['pages'][0]['figures'])
                            q['print_layout']={'figures':copy.deepcopy(reference['print_layout']['figures'][:1])}
                        tree=html.fragment_fromstring(page['html'],create_parent='div')
                        target=next(p for p in tree if ''.join(p.itertext()).lstrip().startswith('b.'))
                        assert len(page['figures'])==1
                        if not tree.xpath('.//*[contains(concat(" ",normalize-space(@class)," ")," figure-anchor ")]'):
                            anchor=etree.Element('div',{'class':'figure-anchor','data-figure-id':page['figures'][0]['id']})
                            target.addprevious(anchor)
                        page['html']=''.join(etree.tostring(p,encoding='unicode',method='html') for p in tree)
                        old=html.fragment_fromstring(before['html'],create_parent='div')
                        assert ''.join(old.itertext())==''.join(tree.itertext())
                        assert [etree.tostring(n,with_tail=False) for n in old.xpath('.//math')]==[etree.tostring(n,with_tail=False) for n in tree.xpath('.//math')]
                        if filename=='manifest.json':assert {k:v for k,v in before.items() if k!='html'}=={k:v for k,v in page.items() if k!='html'}
                        changes.append({'file':filename,'source_key':q['source_key'],'page_id':page['id'],'figure_id':page['figures'][0]['id'],'after':'a段图表说明','before':'b段原始数据','before_html':before['html'],'after_html':page['html']})
        path.write_text(json.dumps(m,ensure_ascii=False,indent=2),'utf-8')
    (QA/'source-changes.json').write_text(json.dumps(changes,ensure_ascii=False,indent=2),'utf-8')
    assert len(changes)==2

m=json.loads((WORK/'manifest.json').read_text('utf-8-sig'))
originals=json.loads((ROOT/'qa/print-rules-20261030/release-manifest.json').read_text('utf-8'))['originals']
m['originals']=originals
(QA/'release-manifest.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),'utf-8')
for c in m['chapters']:c['lessons']=[l for l in c['lessons'] if l['title']=='月考02试卷']
m['originals']=[]
sections={s['id'] for c in m['chapters'] for l in c['lessons'] for s in l['sections']}
m['catalog']['paths']={k:v for k,v in m['catalog']['paths'].items() if k in sections}
(QA/'verified-manifest.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),'utf-8')
print('Captured 1 insertion point; retained 25-question normal-export acceptance paper.')
