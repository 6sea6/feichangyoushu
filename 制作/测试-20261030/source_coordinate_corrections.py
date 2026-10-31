"""Apply reviewed source transcriptions only; this is not a runtime layout rule."""
from pathlib import Path
from lxml import html, etree
import json, copy

def apply_coordinate_corrections(manifest):
    corrections=json.loads(Path(__file__).with_name('source-coordinate-corrections.json').read_text(encoding='utf-8'))
    for chapter in manifest['chapters']:
        for lesson in chapter['lessons']:
            for section in lesson['sections']:
                for question in section['questions']:
                    pairs=corrections.get(question['id'])
                    if not pairs:continue
                    for page in question['pages']:
                        root=html.fromstring('<main>'+page['html']+'</main>');segments=[]
                        def walk(node):
                            if node.text:segments.append((node,'text',node.text))
                            for child in node:
                                walk(child)
                                if child.tail:segments.append((child,'tail',child.tail))
                        walk(root);text=''.join(value for _,_,value in segments);changes={}
                        for original in pairs:
                            start=0
                            while (position:=text.find(original,start))>=0:
                                changes[position]='(';changes[position+len(original)-1]=')';start=position+len(original)
                        offset=0
                        for node,attribute,value in segments:
                            setattr(node,attribute,''.join(changes.get(offset+i,char) for i,char in enumerate(value)));offset+=len(value)
                        if changes:page['html']=''.join(etree.tostring(c,encoding='unicode',method='html') for c in root)
    return manifest
