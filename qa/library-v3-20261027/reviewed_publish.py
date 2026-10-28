"""Publish the already approved library snapshot with retained print semantics."""
from pathlib import Path
import json, zipfile, hashlib, sqlite3, copy, re
from lxml import html
from pipeline import WORK, ROOT, run, manifest, TARGET

SOURCE = WORK/'reviewed-source/workspace'
IMPORTED = WORK/'reviewed-import/workspace'
FINAL = ROOT/'题库数据包/全部题库-1288题-v3.zip'

def publish():
    candidate=WORK/'reviewed-candidate.zip'
    run('reviewed-export',['export-library','--data-dir',SOURCE,'--output',candidate,'--overwrite'])
    doc=manifest(candidate); before=copy.deepcopy(doc)
    assert doc['version']==3 and len(doc['questions'])==1288
    target=next(q for q in doc['questions'] if q['source_key']==TARGET)
    changes=0
    for page in target['pages']:
        page['html'],n=re.subn(r'(求证：)(<i\b[^>]*>)D(</i>\s*为\s*<i\b[^>]*>CE</i>\s*的中点)',r'\1\2F\3',page['html']); changes+=n
    assert changes==1,changes
    assert all(a==b for a,b in zip(before['questions'],doc['questions']) if a['source_key']!=TARGET)
    doc['course']['revision']=max(doc['course']['revision'],manifest(FINAL)['course']['revision']+1)
    corrected=WORK/'reviewed-corrected.zip'
    with zipfile.ZipFile(candidate) as src,zipfile.ZipFile(corrected,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as dest:
        for item in src.infolist():
            raw=json.dumps(doc,ensure_ascii=False,separators=(',',':')).encode() if item.filename=='manifest.json' else src.read(item.filename)
            if item.filename!='manifest.json': assert hashlib.sha256(raw).hexdigest()==Path(item.filename).stem
            dest.writestr(item.filename,raw)
    run('reviewed-validation',['validate',corrected])
    assert not (IMPORTED/'bank.sqlite3').exists(),'Use a fresh independent workspace'
    run('reviewed-import',['import',corrected,'--data-dir',IMPORTED])
    run('reviewed-repeat',['import',corrected,'--data-dir',IMPORTED,'--preview-only','--report',WORK/'reviewed-repeat.json'])
    assert json.loads((WORK/'reviewed-repeat.json').read_text(encoding='utf-8'))['counts']=={'new':0,'updated':0,'conflicts':0,'unchanged':1288}
    run('reviewed-published-export',['export-library','--data-dir',IMPORTED,'--output',FINAL,'--overwrite'])
    final=manifest(FINAL)
    assert doc['questions']==final['questions'],'Canonical content changed during import/re-export'
    assert doc['assets']==final['assets'] and doc['originals']==final['originals']
    with sqlite3.connect(f'{SOURCE.as_uri()}/bank.sqlite3?mode=ro',uri=True) as db:
        questions=[json.loads(p) for p, in db.execute('select payload from questions order by id')]
    by_key={q['source_key']:q for q in final['questions']}
    hinted=0; protected=0
    for q in questions:
        out=by_key[q['source_key']]
        specs={s['id']:s for s in out.get('print_layout',{}).get('figures',[])}
        out_sources={}
        for p in out['pages']:
            for f in p.get('figures',[]): out_sources.setdefault(f['src'],[]).append(specs.get(f['id'],{}))
        for page in q.get('pages') or [{'html':q.get('stem_html','')}]:
            tree=html.fromstring('<main>'+page.get('html','')+'</main>')
            for image in tree.xpath('.//img[@data-print-panel-columns]'):
                source=image.get('src'); cols=int(image.get('data-print-panel-columns')); rows=int(image.get('data-print-panel-rows'))
                assert any(s.get('panel_grid')=={'rows':rows,'columns':cols} and s.get('role')==image.get('data-print-role') for s in out_sources.get(source,[])),(q['source_key'],source)
                hinted+=1
            protected+=len(tree.xpath('.//*[contains(concat(" ",normalize-space(@class)," ")," option-figure ")]'))
    assert hinted==54,hinted
    assert protected>0
    (WORK/'reviewed-publication-proof.json').write_text(json.dumps({'questions':1288,'assets':len(final['assets']),'originals':len(final['originals']),'unchanged_after_repeat':1288,'canonical_import_reexport_equal':True,'print_grid_instances_preserved':hinted,'protected_source_instances':protected,'revision':final['course']['revision'],'sha256':hashlib.sha256(FINAL.read_bytes()).hexdigest(),'path':str(FINAL)},ensure_ascii=False,indent=2),encoding='utf-8')
    print('Complete reviewed package verified',flush=True)

if __name__=='__main__': publish()
