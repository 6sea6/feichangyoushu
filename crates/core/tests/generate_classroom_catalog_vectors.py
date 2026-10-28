"""Pure AST oracle for shared classroom directory planning; never imports storage."""
import ast
import hashlib
import json
import math
import re
import unicodedata
from pathlib import Path

ROOT=Path(__file__).resolve().parents[3]
source=ROOT/'backend/course_catalog.py'
tree=ast.parse(source.read_text(encoding='utf-8'))
namespace=dict(math=math,re=re,unicodedata=unicodedata)
exec(compile(ast.Module(body=[item for item in tree.body if isinstance(item,ast.FunctionDef)],type_ignores=[]),str(source),'exec'),namespace)

def dto(title='第一课时',questions=(),children=(),context='第二章',kind='lesson',identity='lesson'):
    return dict(id=identity,title=title,kind=kind,context=context,questions=list(questions),children=list(children))

def reference(node):
    return dict(id=node['id'],title=node['title'],kind=node['kind'],context=node['context'],questions=[{'id':i} for i in node['questions']],children={str(i):reference(child) for i,child in enumerate(node['children'])})

def all_questions(node):
    yield from node['questions']
    children=node['children'].values() if isinstance(node['children'],dict) else node['children']
    for child in children:yield from all_questions(child)

label_cases=[dict(question=question,fallback='?',expected=namespace['label'](question)) for question in [
    {'label':'第 １２ 题'}, {'label':False,'number':12}, {'label':'  3（1） '}, {'number':1.5},
    {'title':'原题 · 第 17 题'}, {'title':'原题 · 9补充'}, {'title':'普通题'}, {'label':'\x1c 7 \x1f'},
    {'label':None,'number':0},{'label':'','number':'8'},{'label':['A','B']},{'label':{'x':1}},
]]
plans=[]
for name,node,labels,has_sources in [
    ('empty',dto(),{},False),
    ('direct',dto(questions=range(12)),{i:str(i+1) for i in range(12)},False),
    ('sections_and_nested_topic',dto(children=[dto(title='选择题（续）',kind='section',questions=range(12)),dto(title='解答题',kind='section',children=[dto(title='探究',kind='topic',questions=range(12,28))])]),{i:str(i+1) for i in range(28)},False),
    ('two_sources_space',dto(questions=range(15)),{i:str(i+1) for i in range(15)},True),
    ('one_column_fallback',dto(title='题号较长',questions=range(8)),{i:'非常长的原题号与小题组合名称'*4 for i in range(8)},False),
    ('header_too_long',dto(title='非常长的课时名称'*25,questions=[1]),{1:'1'},False),
    ('label_too_long',dto(questions=[1]),{1:'原题号'*500},False),
    ('unicode_width',dto(title='ＡＢＣ αβ ² √😀',questions=range(5)),{i:'题号　'+str(i)+' Ⅷ　ＡＢ' for i in range(5)},False),
]:
    original=reference(node)
    mapped={id(question):labels[question['id']] for question in all_questions(original)}
    case=dict(name=name,node=node,labels=labels,has_sources=has_sources)
    try:
        pages,height=namespace['plan_columns'](original,has_sources,mapped)
        for page in pages:
            for column in page:
                for block in column['blocks']:block['questions']=[question['id'] for question in block['questions']]
        case['plan']=dict(pages=pages,column_height=height)
    except ValueError as error:case['error']=str(error)
    plans.append(case)

wide=[]
for value in range(0x110000):
    if unicodedata.east_asian_width(chr(value)) not in ('W','F'):continue
    if wide and wide[-1][1]+1==value:wide[-1][1]=value
    else:wide.append([value,value])
decimal=[value for value in range(0x110000) if unicodedata.category(chr(value))=='Nd' and unicodedata.decimal(chr(value))==0]
data=dict(version=unicodedata.unidata_version,wide=wide,decimal=decimal)
(ROOT/'crates/core/resources/classroom-unicode15.json').write_text(json.dumps(data,separators=(',',':'))+'\n',encoding='utf-8')
output=dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),labels=label_cases,plans=plans,
            lines=[dict(text=text,size=size,width=width,expected=namespace['lines'](text,size,width)) for text,size,width in [('中文ＡＢ',24,100),('Latin αβ ²√😀',24,100),(' \x1c\u3000\u00a0 ',24,50),('',24,100),('非常长的标题'*30,43,1452)]])
path=ROOT/'crates/core/tests/fixtures/python-classroom-catalog.json'
path.write_text(json.dumps(output,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
print(path)
