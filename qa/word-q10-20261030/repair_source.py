"""Apply source-checked transcription corrections; leave identity/layout/images intact."""
from pathlib import Path
from zipfile import ZipFile
from latex2mathml.converter import convert
from lxml import html as lh, etree
import json, html, re, hashlib, copy

root=Path(__file__).resolve().parents[2]
work=root/'制作/测试-20261030'
qa=Path(__file__).resolve().parent
keys={'test3-q10','test1-q23'}
corrections={line.split(' ',1)[0]:line.split(' ',1)[1] for line in (work/'correct_content.py').read_text(encoding='utf-8').splitlines() if any(line.startswith(k+' ') for k in keys)}
assert corrections.keys()==keys
def markup(text):
    value=''.join(convert(part) if i%2 else html.escape(part).replace('。','.') for i,part in enumerate(text.split('$')))
    return re.sub(r'_{3,}',lambda m:'<span class="blank">'+m[0]+'</span>',value)
changes=[]
for filename in ['manifest.json','manifest-content.json']:
    path=work/filename
    manifest=json.loads(path.read_text(encoding='utf-8'))
    before=copy.deepcopy(manifest)
    for chapter in manifest['chapters']:
        for lesson in chapter['lessons']:
            for section in lesson['sections']:
                for question in section['questions']:
                    if question['id'] not in keys:continue
                    # Both corrections are one classroom page in the existing final layout.
                    assert len(question['pages'])==1
                    old=question['pages'][0]['html']
                    new=''.join('<p>'+markup(part)+'</p>' for part in corrections[question['id']].split(' // '))
                    question['pages'][0]['html']=new
                    changes.append({'file':filename,'id':question['id'],'before_html':old,'after_html':new})
    old_q={q['id']:q for c in before['chapters'] for l in c['lessons'] for s in l['sections'] for q in s['questions']}
    for c in manifest['chapters']:
        for l in c['lessons']:
            for s in l['sections']:
                for q in s['questions']:
                    expected=copy.deepcopy(old_q[q['id']])
                    if q['id'] in keys:expected['pages'][0]['html']=q['pages'][0]['html']
                    assert q==expected
    path.write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf-8')
(qa/'content-changes.json').write_text(json.dumps(changes,ensure_ascii=False,indent=2),encoding='utf-8')
# Recover exact original PDF bytes from the already released package. Downloads were moved.
with ZipFile(root/'题库数据包/七年级第二学期测试-7份175题-v3.zip') as z:
    previous=json.loads(z.read('manifest.json'))
    originals=qa/'originals';originals.mkdir(exist_ok=True)
    pdfs={}
    for item in previous['originals']:
        data=z.read(item['file']);path=originals/Path(item['file']).name
        assert hashlib.sha256(data).hexdigest()==path.stem
        path.write_bytes(data);pdfs[item['id']]=str(path)
manifest=json.loads((work/'manifest.json').read_text(encoding='utf-8'))
for item in manifest['originals']:item['src']=pdfs[item['id']]
(qa/'build-manifest.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf-8')
# This one paper reproduces the feedback page boundary. Only the other corrected
# question is retained for its separate rendering check.
for chapter in manifest['chapters']:
    chapter['lessons']=[l for l in chapter['lessons'] if l['id'] in ['test1','test3']]
    for lesson in chapter['lessons']:
        if lesson['id']=='test1':
            for section in lesson['sections']:
                section['questions']=[q for q in section['questions'] if q['id']=='test1-q23']
            lesson['sections']=[s for s in lesson['sections'] if s['questions']]
manifest['originals']=[]
manifest['catalog']['paths']={k:v for k,v in manifest['catalog']['paths'].items() if any(k==s['id'] for c in manifest['chapters'] for l in c['lessons'] for s in l['sections'])}
(qa/'verify-manifest.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf-8')
print('Corrected 2 source transcriptions; all identities, figures and layout metadata preserved.')
