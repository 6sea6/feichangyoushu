"""Non-executing streaming importer. Source scripts are never evaluated."""
import base64, codecs, hashlib, html, json, re
from html.parser import HTMLParser
from pathlib import Path
from .storage import ASSETS, connect, now

SAFE_TAGS=set('section div p span h1 h2 h3 h4 h5 h6 br hr img ul ol li table thead tbody tr td th b strong i em sub sup svg g path line polyline polygon circle ellipse rect text defs marker math mi mn mo mrow mfrac msup msub msqrt mroot msubsup munderover munder mover mtable mtr mtd annotation semantics'.split())
SAFE_TAGS.update('mtext mfenced menclose mspace mpadded mphantom mmultiscripts mstyle none mprescripts'.split())
VOID={'br','hr','img'}
SAFE_ATTRS={'id','class','title','alt','width','height','viewbox','d','x','y','x1','y1','x2','y2','cx','cy','r','rx','ry','points','fill','stroke','stroke-width','transform','xmlns','display','mathvariant','encoding','colspan','rowspan','data-latex','data-math-role','data-transcription-status'}
SAFE_ATTRS.update({'notation','columnalign','rowalign','lspace','rspace','stretchy','fence','separator','accent','accentunder','linethickness','open','close','separators','mathsize','scriptlevel','displaystyle','columnspacing','rowspacing'})
SAFE_ATTRS.update({'data-figure-id','data-print-role','data-print-complexity','data-print-panel-rows','data-print-panel-columns'})

def asset_bytes(payload):
    if payload.startswith(b'\x89PNG'): return '.png'
    if payload.startswith(b'\xff\xd8'): return '.jpg'
    if payload[:4]==b'RIFF' and payload[8:12]==b'WEBP': return '.webp'
    if payload.startswith(b'GIF'): return '.gif'
    if b'<svg' in payload[:1000].lower():
        low=payload.lower()
        if re.search(rb'<\s*(script|foreignobject|iframe|object|embed)\b',low) or re.search(rb'\bon[a-z]+\s*=',low) or re.search(rb'(?:href|src)\s*=\s*[\"\']\s*(?!#)[^\"\']+',low) or b'<!entity' in low or b'<!doctype' in low or re.search(rb'url\(\s*[\"\']?(?!#)',low):
            raise ValueError('SVG素材包含脚本或外部引用')
        return '.svg'
    raise ValueError('仅允许 PNG/JPEG/WEBP/GIF 图片素材')

def save_image(src, asset_dir=None):
    if not src.startswith('data:'): return src if re.fullmatch(r'/assets/[0-9a-f]{64}\.(png|jpg|webp|gif|svg)',src) else ''
    header, content=src.split(',',1)
    if ';base64' not in header: return ''
    raw=base64.b64decode(content,validate=True)
    name=hashlib.sha256(raw).hexdigest()+asset_bytes(raw)
    directory=Path(asset_dir) if asset_dir is not None else ASSETS
    directory.mkdir(parents=True,exist_ok=True)
    path=directory/name
    if not path.exists(): path.write_bytes(raw)
    return '/assets/'+name

class Sanitizer(HTMLParser):
    def __init__(self, asset_dir=None):
        super().__init__(convert_charrefs=False); self.out=[]; self.suppressed=0;self.asset_dir=asset_dir
    def handle_starttag(self, tag, attrs):
        attrs=dict(attrs)
        if self.suppressed:
            if tag not in VOID:self.suppressed+=1
            return
        if tag in ('script','style','iframe','object','embed','form','button') or set(attrs.get('class','').split())&{'fig-tools','back-link','source-note','page-links'}:
            if tag not in VOID:self.suppressed=1
            return
        if tag not in SAFE_TAGS: return
        cleaned=[]
        for key,value in attrs.items():
            if value is None: continue
            if key=='src' and tag=='img':
                value=save_image(value,self.asset_dir)
                if value: cleaned.append(('src',value))
            elif key in SAFE_ATTRS: cleaned.append((key,value))
        self.out.append('<'+tag+''.join(' '+k+'="'+html.escape(v,quote=True)+'"' for k,v in cleaned)+'>')
    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag,attrs)
        if tag not in VOID: self.handle_endtag(tag)
    def handle_endtag(self, tag):
        if self.suppressed:
            if tag not in VOID:self.suppressed=max(0,self.suppressed-1)
            return
        if tag in SAFE_TAGS and tag not in VOID:self.out.append('</'+tag+'>')
    def handle_data(self, value):
        if not self.suppressed:self.out.append(html.escape(value))
    def handle_entityref(self,name):
        if not self.suppressed:self.out.append('&'+name+';')
    def handle_charref(self,name):
        if not self.suppressed:self.out.append('&#'+name+';')

def sanitize(value, asset_dir=None):
    parser=Sanitizer(asset_dir); parser.feed(value or ''); parser.close(); return ''.join(parser.out)
def plaintext(value):
    return re.sub(r'\s+',' ',html.unescape(re.sub('<[^>]+>',' ',value))).strip()

class CourseParser(HTMLParser):
    def __init__(self, asset_dir=None):
        super().__init__(convert_charrefs=False)
        self.asset_dir=asset_dir
        self.script=None; self.metadata=[]; self.pages=[]; self.current=None; self.depth=0; self.clean=None; self.directory=None;self.dir_depth=0;self.heading=False;self.directory_titles={};self.packed={};self.pack_assets={};self.script_parts=[]
    def handle_starttag(self,tag,attrs):
        a=dict(attrs)
        if tag=='section' and 'directory' in a.get('class','').split() and self.directory is None:
            self.directory=a.get('id');self.dir_depth=1
        elif tag=='section' and self.directory:self.dir_depth+=1
        if tag=='h1' and self.directory:self.heading=True
        if tag=='script':self.script=a.get('id');self.script_parts=[]
        if tag=='section' and 'question' in a.get('class','').split() and self.current is None:
            self.current=a.get('id','page-'+str(len(self.pages))); self.depth=1;self.clean=Sanitizer(self.asset_dir); return
        if self.current is not None:
            if tag=='section':self.depth+=1
            self.clean.handle_starttag(tag,attrs)
    def handle_startendtag(self,tag,attrs):
        if self.current is not None:self.clean.handle_startendtag(tag,attrs)
    def handle_endtag(self,tag):
        if tag=='h1':self.heading=False
        if tag=='section' and self.directory:
            self.dir_depth-=1
            if self.dir_depth==0:self.directory=None
        if tag=='script':
            if self.script and self.script.startswith('packed-page-'):self.packed[self.script[12:]]=json.loads(''.join(self.script_parts))
            elif self.script and self.script.startswith('packed-asset-'):self.pack_assets[self.script[13:]]=''.join(self.script_parts).strip()
            self.script=None
        if self.current is not None:
            if tag=='section':
                self.depth-=1
                if self.depth==0:
                    self.pages.append({'id':self.current,'html':''.join(self.clean.out)});self.current=None;self.clean=None;return
            self.clean.handle_endtag(tag)
    def handle_data(self,value):
        if self.directory and self.heading:self.directory_titles[self.directory]=self.directory_titles.get(self.directory,'')+value
        if self.script=='course-data':self.metadata.append(value)
        elif self.script and self.script.startswith(('packed-page-','packed-asset-')):self.script_parts.append(value)
        if self.current is not None:self.clean.handle_data(value)
    def handle_entityref(self,name):
        if self.current is not None:self.clean.handle_entityref(name)
    def handle_charref(self,name):
        if self.current is not None:self.clean.handle_charref(name)

def read_source(path, progress=lambda *args:None, asset_dir=None):
    path=Path(path).resolve()
    if not path.is_file() or path.suffix.lower() not in ('.html','.htm'):raise ValueError('请选择存在的HTML文件')
    parser=CourseParser(asset_dir); digest=hashlib.sha256(); consumed=0;size=path.stat().st_size
    decoder=codecs.getincrementaldecoder('utf-8')()
    with path.open('rb') as source:
        while chunk:=source.read(1024*1024):
            digest.update(chunk); consumed+=len(chunk); parser.feed(decoder.decode(chunk))
            progress(min(85,int(consumed/size*85)),f'安全提取题目页和图片 {consumed//1048576}/{size//1048576} MB')
        parser.feed(decoder.decode(b'',final=True));parser.close()
    if parser.packed:
        for page_html in parser.packed.values():
            def resolve(match):
                attrs=match.group(0); asset=parser.pack_assets.get(match.group(1))
                if asset is None:raise ValueError('packed素材缺失：'+match.group(1))
                return attrs+' src="data:application/octet-stream;base64,'+asset+'"'
            page_html=re.sub(r'data-pack-asset="([^"]+)"',resolve,page_html)
            parser.feed(page_html)
    if not parser.metadata or not parser.pages:raise ValueError('此HTML未找到 course-data 和题目页；请使用受支持的触控课件')
    metadata=json.loads(''.join(parser.metadata)); page_meta=metadata.get('pages',{})
    chapter_labels={};lesson_labels={};group_labels={g['id']:g.get('title',g['id']) for g in metadata.get('groups',[])}
    for page_id,info in page_meta.items():
        label=parser.directory_titles.get(page_id,'').strip()
        if label and info.get('kind')=='chapter':chapter_labels[info.get('chapter')]=label
        if label and info.get('kind')=='lesson':lesson_labels[info.get('lesson')]=label
    merged={}
    for page in parser.pages:
        info=page_meta.get(page['id'],{}); group=info.get('group','导入题目'); qkey=str(info.get('question') or re.sub(r'-p\d+$','',page['id']))
        key=str(metadata.get('id') or digest.hexdigest()[:16])+':'+str(group)+':'+qkey
        if key not in merged:
            chapter=info.get('chapter','');lesson=info.get('lesson','')
            merged[key]={'source_key':key,'source_question_id':qkey,'title':info.get('title') or qkey,'group':group_labels.get(group,group),'source_group':group,'chapter':chapter_labels.get(chapter,str(chapter or '')),'source_chapter':chapter,'lesson':lesson_labels.get(lesson,str(lesson or '')),'source_lesson':lesson,'pages':[],'knowledge':[],'methods':[],'difficulty':3,'answer_html':'','answer_reviewed':False,'latex':'','notes':'','reviewed':False,'revision':1,'created_at':now(),'source_sha256':digest.hexdigest(),'source_file':path.name,'sources':[]}
        merged[key]['sources'].extend(x for x in info.get('sources',[]) if x not in merged[key]['sources'])
        merged[key]['pages'].append(page)
    for key,q in merged.items():
        q['stem_html']=''.join('<div class="source-page">'+p['html']+'</div>' for p in q['pages'])
        q['plain_text']=plaintext(q['stem_html'])
        heading=re.search(r'<h[1-6][^>]*>(.*?)</h[1-6]>',q['stem_html'],re.S)
        heading=heading or re.search(r'<div[^>]*class="[^"]*slide-title[^"]*"[^>]*>(.*?)</div>',q['stem_html'],re.S)
        if heading:q['title']=plaintext(heading.group(1))[:200]
    return {'records':list(merged.values()),'questions':len(merged),'pages':len(parser.pages),'source_sha256':digest.hexdigest(),'declared_counts':metadata.get('counts',{})}


def preview_source_update(path, progress=lambda *args:None, transcription_path=None, asset_dir=None, auto_transcribe=True):
    from .transcription import TRANSCRIPTION_VERSION
    result=read_source(path,progress,asset_dir)
    overrides=json.loads(Path(transcription_path).read_text(encoding='utf8')) if transcription_path else {}
    changes=[]; pending=[]; inserted=updated=skipped=0
    with connect() as c:
        existing={r['source_key']:(r['id'],json.loads(r['payload'])) for r in c.execute('SELECT id,source_key,payload FROM questions')}
    for q in result['records']:
        key=q['source_key']; old=existing.get(key)
        q['source_pages']=q['pages']
        if old and old[1].get('source_sha256')==q['source_sha256'] and (old[1].get('transcription_status')=='reviewed' or (old[1].get('transcription_status')=='structured_candidate' and old[1].get('transcription',{}).get('method')==TRANSCRIPTION_VERSION)):
            for f in ('stem_html','plain_text','pages','source_original_html','transcription','transcription_status','transcription_warnings'): 
                if f in old[1]:q[f]=old[1][f]
        override=overrides.get(key,overrides.get(q['source_question_id']))
        if not override and auto_transcribe and 'source-panel' in q['stem_html'] and q.get('transcription_status') not in ('reviewed','structured_candidate'):
            from .transcription import transcribe_question
            override=transcribe_question(q,asset_dir or ASSETS)
        if override:
            q['source_original_html']=q['stem_html']
            q['pages']=[dict(page,html=sanitize(page['html'],asset_dir)) for page in (override.get('pages') or [{'id':q['source_question_id']+'-transcribed','html':override['stem_html']}])]
            q['stem_html']=''.join('<div class="source-page">'+page['html']+'</div>' for page in q['pages']);q['plain_text']=plaintext(q['stem_html'])
            q['transcription']=override.get('transcription',{})
        elif q.get('transcription_status') not in ('reviewed','structured_candidate') and 'source-panel' in q['stem_html']:
            q['transcription']={'status':'pending','reason':'whole_question_image_requires_verified_structured_transcription'}
        q['transcription_status']=q.get('transcription',{}).get('status','original_text')
        q['transcription_warnings']=[q['transcription']['reason']] if q.get('transcription',{}).get('reason') else []
        if q['transcription_status']=='pending':pending.append(key)
        if old:
            identity,previous=old
            fields=[f for f in ('stem_html','sources','title','transcription_status','transcription_warnings') if previous.get(f)!=q.get(f)]
            q['_expected_revision']=previous.get('revision',1);q['_expected_source_sha256']=previous.get('source_sha256');q['_id']=identity
            if fields:
                updated+=1;changes.append({'id':identity,'source_key':key,'kind':'updated','changed_fields':fields})
            else:skipped+=1
        else:
            inserted+=1;changes.append({'id':None,'source_key':key,'kind':'inserted','changed_fields':['stem_html']})
    result.update(inserted=inserted,updated=updated,skipped=skipped,changes=changes,pending=pending)
    return result


def apply_source_update(preview):
    inserted=updated=skipped=0
    source_fields=('stem_html','plain_text','pages','sources','title','source_sha256','source_file','source_original_html','transcription','transcription_status','transcription_warnings','source_pages')
    with connect() as c:
        c.execute('BEGIN IMMEDIATE')
        for q0 in preview['records']:
            q=dict(q0);expected=q.pop('_expected_revision',None);expected_sha=q.pop('_expected_source_sha256',None);q.pop('_id',None)
            row=c.execute('SELECT id,payload FROM questions WHERE source_key=?',(q['source_key'],)).fetchone()
            if row:
                old=json.loads(row['payload'])
                if all(old.get(f)==q.get(f) for f in ('stem_html','sources','title','transcription_status','transcription_warnings')):skipped+=1;continue
                if expected is None or old.get('revision',1)!=expected or old.get('source_sha256')!=expected_sha:raise ValueError('来源更新期间题目已变化，请重新预览：'+q['source_key'])
                for f in source_fields:
                    if f in q:old[f]=q[f]
                old['revision']=old.get('revision',1)+1;old['answer_reviewed']=False;old['reviewed']=False
                c.execute('UPDATE questions SET payload=? WHERE id=?',(json.dumps(old,ensure_ascii=False),row['id']));updated+=1
            else:
                if expected is not None:raise ValueError('预览后题目已删除，请重新预览')
                c.execute('INSERT INTO questions(source_key,payload) VALUES (?,?)',(q['source_key'],json.dumps(q,ensure_ascii=False)));inserted+=1
    return {'inserted':inserted,'updated':updated,'skipped':skipped,'questions':len(preview['records'])}


def import_html(path, progress=lambda *args:None, mode='skip', transcription_path=None):
    preview=preview_source_update(path,progress,transcription_path)
    if mode=='preview':return preview
    if mode=='skip':
        preview['records']=[q for q in preview['records'] if '_id' not in q]
    elif mode!='update':raise ValueError('mode must be skip, preview, or update')
    result=apply_source_update(preview)
    result['questions']=preview['questions']
    result.update(pages=preview['pages'],source_sha256=preview['source_sha256'],declared_counts=preview['declared_counts'],assets=len(list(ASSETS.iterdir())))
    result['skipped']+=preview['skipped']+(preview['updated'] if mode=='skip' else 0)
    progress(100,'导入完成');return result

if __name__=='__main__':
    import sys
    from . import storage
    last=[-1]
    def report(percent,message):
        if percent//10!=last[0]:
            print(message,flush=True);last[0]=percent//10
    print(json.dumps(import_html(sys.argv[1],report),ensure_ascii=False))
