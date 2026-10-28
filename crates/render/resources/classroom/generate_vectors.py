"""AST-isolated old classroom oracle, using only temporary synthetic assets."""
import ast
import base64
import copy
import hashlib
import html
import io
import json
import mimetypes
import re
import sys
import tempfile
import types
from dataclasses import dataclass,field
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote,urlparse
from PIL import Image
from bs4 import BeautifulSoup

ROOT=Path(__file__).resolve().parents[4]
HERE=Path(__file__).resolve().parent

def definitions(relative,names=None):
    tree=ast.parse((ROOT/relative).read_text(encoding='utf-8-sig'),filename=relative)
    nodes=[node for node in tree.body if isinstance(node,(ast.FunctionDef,ast.ClassDef)) and (names is None or node.name in names)]
    return compile(ast.Module(body=nodes,type_ignores=[]),relative,'exec')

def namespace():
    package=types.ModuleType('_classroom_reference');package.__path__=[];sys.modules[package.__name__]=package
    ns=dict(__name__=package.__name__,__package__=package.__name__,base64=base64,hashlib=hashlib,html=html,io=io,json=json,re=re,Path=Path,Image=Image,mimetypes=mimetypes,unquote=unquote,urlparse=urlparse,HTMLParser=HTMLParser,dataclass=dataclass,field=field)
    exec(definitions('backend/exports.py',{'Node','TreeParser','_group_options','_image_bytes','_blank_glyphs_only','_safe_html','_question_pages'}),ns)
    exports=types.ModuleType(package.__name__+'.exports');exports.__dict__.update(ns);exports.__name__=package.__name__+'.exports'
    exports._html_source_pages=lambda q:None if not q.get('_original_html') else [(page['id'],ns['TreeParser'](page['html']).root,page['classes'])for page in q['_original_html']]
    sys.modules[exports.__name__]=exports
    catalog=types.ModuleType(package.__name__+'.course_catalog');catalog.__dict__.update(math=__import__('math'),unicodedata=__import__('unicodedata'),re=re)
    exec(definitions('backend/course_catalog.py'),catalog.__dict__);sys.modules[catalog.__name__]=catalog
    navigation=types.ModuleType(package.__name__+'.catalog_structure');navigation.__dict__.update(copy=copy,re=re,hashlib=hashlib,legacy_paths=lambda:{})
    exec(definitions('backend/catalog_structure.py',{'navigation_path','navigation_source'}),navigation.__dict__)
    navigation.FIGURE_DEFAULTS=dict(figure_height=360,figure_center_x=1040,figure_top=350,figure_right=1514,figure_max_width=1200,figure_text_gap=18)
    sys.modules[navigation.__name__]=navigation
    revision=types.ModuleType(package.__name__+'.runtime_revision');revision.LOADED_SOURCE_REVISION='fixed-classroom-oracle';sys.modules[revision.__name__]=revision
    ns['uuid']=types.SimpleNamespace(uuid4=lambda:types.SimpleNamespace(hex='0'*32));ns['TEMPLATE']=ROOT/'backend/course_template'
    exec(definitions('backend/course_html.py'),ns)
    return ns,catalog,navigation

def path(section='选择题',source='教材',course='课程'):
    return [dict(id=course,title=course,kind='course'),dict(id='chapter',title='第二章',kind='chapter'),dict(id='lesson',title='第一课时',kind='lesson'),dict(id=section,title=section,kind='section')]

def question(identity,**patch):
    q=dict(id=identity,title='题目',label=str(identity),source_key='test:'+str(identity),source_group='lesson-practice',catalog_path=path(),catalog_source=dict(id='source-A',title='教材练习'),stem_html='<p>虚构题目条件与问题。</p>',answer_html='',answer_reviewed=False)
    q.update(patch);return q

def make_dto(q,catalog,navigation):
    original=q.get('_original_html');semantic=q.get('course_layout') if not q.get('body_edited') else None
    pages=[]
    if semantic:
        for page in semantic:
            roles={figure['id']:figure.get('role')for figure in q.get('print_layout',{}).get('figures',[])}
            figures=[dict(figure,role=roles.get(figure['id']))for figure in page.get('figures',[])]
            pages.append(dict(mode='semantic',id=page.get('id',''),html=page.get('html',''),layout=page.get('layout','text'),compact=page.get('compact',False),figures=figures))
    elif original:
        pages=[dict(mode='original_html',id=page['id'],html=page['html'],classes=page['classes'])for page in original]
    else:
        pages=[dict(mode='edited_legacy',id=identity,html=source)for identity,source in ns['_question_pages'](q)]
    nav=navigation.navigation_path(q)
    return dict(id=str(q['id']),label=catalog.label(q),path=nav,source=navigation.navigation_source(q),source_group=q.get('source_group',''),lesson_title=next((entry['title']for entry in nav if entry['kind']=='lesson'),''),pages=pages,answer_html=q.get('answer_html',''),answer_reviewed=q.get('answer_reviewed',False),classroom_layout=q.get('classroom_layout'))

ns,catalog,navigation=namespace()
svg=b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 500 350"><path d="M10 300L200 20 490 300Z" fill="none" stroke="black"/></svg>'
asset_name=hashlib.sha256(svg).hexdigest()+'.svg';src='/assets/'+asset_name
figure=lambda identity,**extra:dict(id=identity,src=src,asset_id='asset-shared',alt='三角形',**extra)
choices=''.join('<p class="option"><span class="option-label">'+label+'.</span><math><mi>x</mi></math></p>'for label in 'ABCD')
cases=[
 ('semantic_sources_and_answer',True,[question(1,course_layout=[dict(id='semantic-page',layout='right',html='<p>分式 <math><mfrac><mn>1</mn><mn>2</mn></mfrac></math></p>',figures=[figure('right-figure')]),dict(id='continued-page',layout='text',html='<p>续页条件</p>',figures=[figure('one-figure')])],answer_html='<p>已核验答案</p>',answer_reviewed=True),question(2,catalog_source=dict(id='source-B',title='补充练习'),course_layout=[dict(id='options-page',layout='options',html='<p>选择相应题图。</p>',figures=[figure('option-'+label,label=label)for label in 'ABCD'])],answer_html='<p>不得输出未核验答案</p>')]),
 ('edited_options_figures',False,[question(3,body_edited=True,stem_html='<div class="slide-head">旧题头</div><div class="qtext"><p>选择题</p>'+choices+'</div><div class="figure-group"><img src="'+src+'"><div class="figure-caption">图1</div></div><p class="blank">＿＿</p>')]),
 ('original_geometry',False,[question(4,_original_html=[dict(id='original-page',classes=['source-layout','layout-right'],html='<div class="slide-head">旧题头</div><div class="qtext" style="left:80px;top:120px;width:850px"><p>原稿几何</p></div><div class="figure-group" style="left:980px;top:300px;width:400px"><img src="'+src+'"></div>')])]),
 ('cards_two_courses',False,[question(5,catalog_path=path(course='课程甲')),question(6,catalog_path=path(course='课程乙'))]),
 ('catalog_pagination',False,[question(i+100,label=str(i+1))for i in range(32)]),
]
output=dict(sources={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in ['backend/course_html.py','backend/exports.py','backend/course_catalog.py','backend/catalog_structure.py']},assets=[dict(src=src,bytes=base64.b64encode(svg).decode(),mime='image/svg+xml',width=500,height=350)],cases=[])
with tempfile.TemporaryDirectory(prefix='classroom-oracle-') as temporary:
    assets=Path(temporary)/'assets';assets.mkdir();(assets/asset_name).write_bytes(svg)
    for name,teacher,questions in cases:
        before=copy.deepcopy(questions);target=Path(temporary)/'classroom.html'
        ns['export_course_html'](questions,teacher,target,assets,'虚构课堂 <离线>')
        assert questions==before
        parsed=BeautifulSoup(target.read_text(encoding='utf8'),'html.parser')
        course=json.loads(parsed.find(id='course-data').string)
        packed=json.loads(parsed.find(id='pack-data').string)
        pages={record['id'][12:]:json.loads(record.string)for record in parsed.select('#packed-pages > script')}
        encoded={record['id'][13:]:record.string for record in parsed.select('#packed-assets > script')}
        dto=dict(title=course['title'],filename='classroom.html',generator_revision='fixed-classroom-oracle',course_id=course['id'],teacher=teacher,questions=[make_dto(q,catalog,navigation)for q in questions])
        output['cases'].append(dict(name=name,document=dto,course=course,pack=packed,pages=pages,encoded=encoded))
path=HERE/'python-classroom.json';path.write_text(json.dumps(output,ensure_ascii=False,indent=2)+'\n',encoding='utf8');print(path)
