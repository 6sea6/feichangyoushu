"""Read-only source; one diagnostic DOCX, four controlled XML variants.
This is a diagnostic artifact, never a replacement export or question update.
"""
from pathlib import Path
from zipfile import ZipFile,ZIP_DEFLATED
from copy import deepcopy
from lxml import etree as E
from hashlib import sha256
import json
Q=Path(__file__).resolve().parent
SOURCE=Q.parent/'figure-layout-choice-20261101/service-exports/catalog-docx.docx'
OUT=Q/'分页约束对照.docx'
assert not OUT.exists(), 'Diagnostic output must be new'
N={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main',
   'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing',
   'pic':'http://schemas.openxmlformats.org/drawingml/2006/picture'}
def tag(s): return '{'+N['w']+'}'+s
def text(e):return ''.join(e.xpath('.//w:t/text()',namespaces=N))
with ZipFile(SOURCE) as src:
    root=E.fromstring(src.read('word/document.xml'))
    body=root.find('w:body',N)
    limit=next(i for i,e in enumerate(body) if text(e).startswith('11. '))
    original=list(body)[:limit]
    section=deepcopy(body.find('w:sectPr',N))
    for e in list(body):body.remove(e)
    audit=[]
    cases=[('O','原结构',False,False),('A','图板内取消重复绑定',True,False),
           ('B','旁排正文取消选项绑定',False,True),('C','两类约束同时取消',True,True)]
    for index,(code,label,atomic,stem) in enumerate(cases):
        blocks=deepcopy(original)
        first=blocks[0].find('.//w:t',N);first.text=f'分页诊断 {code}：{label}'
        atomic_count=stem_count=0
        for block in blocks:
            if atomic:
                rows=block.xpath('.//w:tr[w:trPr/w:cantSplit][count(w:tc)=1][w:tc/w:tbl][.//w:drawing]',namespaces=N)
                for row in rows:
                    for keep in row.xpath('.//w:pPr/w:keepNext',namespaces=N):
                        keep.getparent().remove(keep);atomic_count+=1
            if stem and E.QName(block).localname=='tbl':
                rows=block.findall('w:tr',N)
                if len(rows)==1 and len(rows[0].findall('w:tc',N))==3:
                    cells=rows[0].findall('w:tc',N)
                    if cells[2].xpath('.//w:drawing',namespaces=N):
                        paragraphs=cells[0].findall('w:p',N)
                        if len(paragraphs)>1:
                            for keep in paragraphs[0].xpath('./w:pPr/w:keepNext',namespaces=N):
                                keep.getparent().remove(keep);stem_count+=1
            # Fit groups must remain independent across duplicated sections.
            for fit in block.xpath('.//w:fitText[@w:id]',namespaces=N):
                attr=tag('id');fit.set(attr,str(int(fit.get(attr))+index*10000))
        if index:
            paragraph=E.SubElement(body,tag('p'))
            run=E.SubElement(paragraph,tag('r'));br=E.SubElement(run,tag('br'));br.set(tag('type'),'page')
        for block in blocks:body.append(block)
        audit.append({'case':code,'label':label,'removed_atomic_keepNext':atomic_count,'removed_stem_keepNext':stem_count})
    body.append(section)
    for i,drawing in enumerate(root.xpath('//wp:docPr',namespaces=N),1):drawing.set('id',str(i))
    doc=E.tostring(root,encoding='UTF-8',xml_declaration=True,standalone=True)
    media={name:sha256(src.read(name)).hexdigest()for name in src.namelist()if name.startswith('word/media/')}
    with ZipFile(OUT,'w',ZIP_DEFLATED) as out:
        for info in src.infolist():out.writestr(deepcopy(info),doc if info.filename=='word/document.xml' else src.read(info.filename))
with ZipFile(OUT) as final:
    assert media=={name:sha256(final.read(name)).hexdigest()for name in final.namelist()if name.startswith('word/media/')}
(Q/'probe.json').write_text(json.dumps({'source':str(SOURCE),'output':str(OUT),'source_sha256':sha256(SOURCE.read_bytes()).hexdigest(),'cases':audit,'media_unchanged':True},ensure_ascii=False,indent=2),'utf-8')
print(json.dumps(audit,ensure_ascii=False))
print(OUT)
