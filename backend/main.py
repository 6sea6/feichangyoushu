import json, math, os, re, shutil, sqlite3, threading, time, uuid, zipfile, hashlib, sys
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from fastapi import FastAPI, HTTPException, Request, UploadFile, File
from fastapi.responses import FileResponse, Response
from urllib.parse import quote
from fastapi.staticfiles import StaticFiles
from . import storage as s
from .importer import import_html, sanitize, plaintext
from . import content_exchange, source_updates, package_import
from .formulas import render_formulas
from .question_types import QUESTION_TYPES, question_type as derive_question_type, preview_question

app=FastAPI(title='本地数学题库',version='1.0.0')
from .runtime_revision import LOADED_SOURCE_REVISION
pool=ThreadPoolExecutor(max_workers=2)
SOURCE_DEFAULT='' if getattr(sys,'frozen',False) else r'E:\实验\文\初二数学触控课件.html'

@app.middleware('http')
async def local_only(request:Request,call_next):
    host=request.url.hostname
    if host not in ('127.0.0.1','localhost','::1','testserver'):
        from fastapi.responses import JSONResponse
        return JSONResponse({'detail':'仅允许本机访问'},status_code=403)
    origin=request.headers.get('origin')
    same_origin=request.url.scheme+'://'+request.url.netloc
    if origin and origin not in (same_origin,'http://localhost:5173','http://127.0.0.1:5173'):
        from fastapi.responses import JSONResponse
        return JSONResponse({'detail':'拒绝跨站请求'},status_code=403)
    response=await call_next(request)
    response.headers['X-Content-Type-Options']='nosniff'
    response.headers['Referrer-Policy']='no-referrer'
    return response

def required(table,identity):
    result=s.get(table,identity)
    if result is None:raise HTTPException(404,'记录不存在')
    return result

def normalized_question(patch,existing=None):
    q=dict(existing or {'source_key':'manual:'+uuid.uuid4().hex,'title':'新题目','group':'手工录入','chapter':'','lesson':'','pages':[],'knowledge':[],'methods':[],'difficulty':3,'answer_html':'','latex':'','notes':'','reviewed':False,'revision':0,'created_at':s.now()})
    original_stem=q.get('stem_html','')
    original_pages=q.get('pages',[])
    original_answer=q.get('answer_html','')
    for field in ('title','group','chapter','lesson','latex','notes','reviewed','answer_reviewed','source_image','source_page_image','ocr_text','needs_image_review'):
        if field in patch:q[field]=patch[field]
    for field in ('knowledge','methods'):
        if field in patch:
            if not isinstance(patch[field],list):raise HTTPException(422,field+'必须为数组')
            q[field]=list(dict.fromkeys(str(x).strip()[:100] for x in patch[field] if str(x).strip()))[:100]
    if 'difficulty' in patch:
        try:q['difficulty']=int(patch['difficulty'])
        except (ValueError,TypeError):raise HTTPException(422,'难度必须为1到5')
        if q['difficulty'] not in range(1,6):raise HTTPException(422,'难度必须为1到5')
    try:
        for field in ('stem_html','answer_html'):
            if field in patch:
                rendered,warnings,formula_sources=render_formulas(sanitize(str(patch[field])))
                q[field]=sanitize(rendered)
                if warnings:q['needs_formula_review']=True;q['notes']=str(q.get('notes',''))+'\n'+'\n'.join(warnings)
                if formula_sources and not q.get('latex'):q['latex']='\n'.join(formula_sources)
    except Exception as exc:raise HTTPException(422,'题目包含无效素材：'+str(exc))
    q.setdefault('stem_html','')
    if not q['stem_html'].strip():raise HTTPException(422,'题干不能为空')
    if 'pages' in patch:
        if not isinstance(patch['pages'],list) or not patch['pages']:raise HTTPException(422,'题目页不能为空')
        try:q['pages']=[{'id':str(p.get('id') or q['source_key']+'-p'+str(i+1)),'html':sanitize(render_formulas(sanitize(str(p['html'])))[0])} for i,p in enumerate(patch['pages'])]
        except Exception as exc:raise HTTPException(422,'题目页格式无效：'+str(exc))
        q['stem_html']=''.join('<div class="source-page">'+p['html']+'</div>' for p in q['pages'])
    elif 'stem_html' in patch and q['stem_html']!=original_stem:q['pages']=[{'id':q['source_key'],'html':q['stem_html']}]
    if existing and (q['stem_html']!=original_stem or q.get('pages',[])!=original_pages):q['body_edited']=True
    if (q.get('answer_html','')!=original_answer or q['stem_html']!=original_stem) and 'answer_reviewed' not in patch:q['answer_reviewed']=False
    q.setdefault('answer_reviewed',False)
    if q.get('transcription_status'):
        if 'reviewed' in patch and patch['reviewed'] is True:
            q['transcription_status']='reviewed'
            q['transcription']={**q.get('transcription',{}),'status':'reviewed','verified':True}
        elif q['stem_html']!=original_stem or ('reviewed' in patch and patch['reviewed'] is False):
            q['reviewed']=False
            status='pending' if q['transcription_status']=='pending' else 'structured_candidate'
            q['transcription_status']=status
            q['transcription']={**q.get('transcription',{}),'status':status,'verified':False}
    if 'print_layout' in patch:q['print_layout']=patch['print_layout']
    from .question_content import validate_question_content,search_text
    try:validate_question_content(q,s.ASSETS)
    except (ValueError,KeyError,TypeError,OSError) as exc:raise HTTPException(422,'正文与题图关联无效：'+str(exc))
    q['plain_text']=search_text(q['stem_html'])+(' '+q.get('ocr_text','') if q.get('ocr_text') else '');q['revision']=q.get('revision',0)+1;q['updated_at']=s.now()
    return q

@app.get('/api/health')
def health():return {'status':'ok','data_dir':str(s.DATA),'version':'1.0.0',
                     'source_revision':LOADED_SOURCE_REVISION,'project_dir':str(s.ROOT),'process_id':os.getpid()}

@app.get('/api/meta')
def meta():
    questions=s.all_items('questions')
    return {**{name:sorted(set(v for q in questions for v in (q.get(name,[]) if name in ('knowledge','methods') else [q.get(name,'')]) if v)) for name in ('knowledge','methods')},'question_types':list(QUESTION_TYPES),'question_type_counts':{kind:sum(derive_question_type(q)==kind for q in questions) for kind in QUESTION_TYPES},'groups':sorted(set(q.get('group','') for q in questions if q.get('group'))),'chapters':sorted(set(q.get('chapter','') for q in questions if q.get('chapter'))),'lessons':sorted(set(q.get('lesson','') for q in questions if q.get('lesson'))),'counts':{'questions':len(questions),'assets':len(list(s.ASSETS.iterdir())),'baskets':len(s.all_items('baskets')),'mistakes':len(s.all_items('mistakes'))},'default_import_path':SOURCE_DEFAULT}

@app.get('/api/questions')
def questions(q:str='',group:str='',chapter:str='',lesson:str='',knowledge:str='',method:str='',difficulty:int|None=None,page:int=1,page_size:int=16,question_type:str=''):
    items=s.all_items('questions');terms=q.casefold().split()
    identity=re.fullmatch(r'(?:no\.?\s*|#\s*)?([0-9]+)',q.strip(),re.IGNORECASE)
    for key,value in (('group',group),('chapter',chapter),('lesson',lesson),('difficulty',difficulty)):
        if value is not None and value!='':items=[x for x in items if x.get(key)==value]
    if question_type:items=[x for x in items if derive_question_type(x)==question_type]
    if knowledge:items=[x for x in items if knowledge in x.get('knowledge',[])]
    if method:items=[x for x in items if method in x.get('methods',[])]
    if identity:items=[x for x in items if x['id']==int(identity.group(1))]
    elif terms:items=[x for x in items if all(term in ' '.join([x.get('plain_text',''),x.get('title',''),x.get('notes',''),' '.join(x.get('knowledge',[])+x.get('methods',[]))]).casefold() for term in terms)]
    page=max(1,page);page_size=max(1,min(100,page_size));total=len(items)
    return {'items':[preview_question(x) for x in items[(page-1)*page_size:page*page_size]],'total':total,'page':page,'page_size':page_size}

@app.get('/api/questions/{identity}')
def question(identity:int):return preview_question(required('questions',identity))
@app.post('/api/questions')
def create_question(patch:dict):
    q=normalized_question(patch);return preview_question(s.put('questions',q,source_key=q['source_key']))
@app.patch('/api/questions/{identity}')
def edit_question(identity:int,patch:dict):
    q=required('questions',identity)
    if 'expected_revision' in patch and patch['expected_revision']!=q['revision']:raise HTTPException(409,'题目已被更新，请重新打开后保存')
    return preview_question(s.put('questions',normalized_question(patch,q),identity))
@app.delete('/api/questions/{identity}')
def delete_question(identity:int):
    required('questions',identity)
    with s.connect() as c:
        c.execute('DELETE FROM mistakes WHERE question_id=?',(identity,));c.execute('DELETE FROM questions WHERE id=?',(identity,))
    return {'ok':True}

def answer_space_value(value):
    try:
        lines=int(value)
        if isinstance(value,bool) or not 0<=lines<=30 or lines!=float(value):raise ValueError()
        return lines
    except (ValueError,TypeError,OverflowError):
        raise HTTPException(422,'答题空行数应为0至30的整数')


def normalize_basket(patch,existing=None):
    b=dict(existing or {'name':'新练习','question_ids':[],'items':[],'settings':{'default_score':5,'answer_space':3,'space_mode':'auto'},'created_at':s.now()})
    b['name']=str(patch.get('name',b['name']))[:200]
    b['settings']={**b.get('settings',{}),**patch.get('settings',{})}
    settings=b['settings']
    settings['space_mode']=settings.get('space_mode','auto')
    if settings['space_mode'] not in ('auto','manual'):raise HTTPException(422,'答题空间模式无效')
    try:
        settings['default_score']=float(settings.get('default_score',5));settings['answer_space']=answer_space_value(settings.get('answer_space',3))
        if not 0<=settings['default_score']<=1000 or not 0<=settings['answer_space']<=30:raise ValueError()
    except (ValueError,TypeError):raise HTTPException(422,'分值应为0至1000，留白为0至30行')
    if 'items' in patch:
        b['items']=patch['items'];b['question_ids']=[item['question_id'] for item in b['items']]
    elif 'question_ids' in patch:
        b['question_ids']=list(dict.fromkeys(int(x) for x in patch['question_ids']))
        old={item['question_id']:item for item in b.get('items',[])}
        b['items']=[old.get(i,{'question_id':i}) for i in b['question_ids']]
    for item in b['items']:
        required('questions',int(item['question_id']))
        try:
            item['score']=float(item.get('score',settings['default_score']));item['answer_space']=int(item.get('answer_space',settings['answer_space']))
            if not 0<=item['score']<=1000 or not 0<=item['answer_space']<=30:raise ValueError()
        except (ValueError,TypeError):raise HTTPException(422,'题目分值或留白超出范围')
    b['updated_at']=s.now();return b

def basket_result(identity):
    b=required('baskets',identity)
    b['snapshots']=[{k:snap[k] for k in ('id','created_at','title')} for snap in s.all_items('snapshots') if snap.get('basket_id')==identity]
    return b
@app.get('/api/baskets')
def baskets():return [basket_result(b['id']) for b in s.all_items('baskets')]
@app.post('/api/baskets')
def create_basket(patch:dict):return s.put('baskets',normalize_basket(patch))
@app.get('/api/baskets/{identity}')
def basket(identity:int):return basket_result(identity)
@app.patch('/api/baskets/{identity}')
def update_basket(identity:int,patch:dict):return s.put('baskets',normalize_basket(patch,required('baskets',identity)),identity)
@app.delete('/api/baskets/{identity}')
def delete_basket(identity:int):
    with s.connect() as c:c.execute('DELETE FROM baskets WHERE id=?',(identity,))
    return {'ok':True}

def basket_questions(b):
    return [dict(required('questions',int(item['question_id'])),score=item['score'],answer_space=item['answer_space']) for item in b.get('items',[])]
@app.post('/api/baskets/{identity}/snapshot')
def snapshot(identity:int):
    b=required('baskets',identity)
    return s.put('snapshots',{'basket_id':identity,'title':b['name'],'created_at':s.now(),'questions':basket_questions(b),'settings':b['settings'],'items':b['items']},basket_id=identity)
@app.get('/api/snapshots/{identity}')
def get_snapshot(identity:int):return required('snapshots',identity)
@app.post('/api/baskets/{identity}/export')
def export(identity:int,patch:dict):
    b=required('baskets',identity);format=patch.get('format','html');teacher=bool(patch.get('teacher',False))
    if format not in ('html','docx','pdf'):raise HTTPException(422,'导出格式须为html/docx/pdf')
    if patch.get('snapshot_id'):
        snap=required('snapshots',int(patch['snapshot_id']))
        if snap['basket_id']!=identity:raise HTTPException(422,'快照不属于当前选题篮')
        items=snap['questions'];title=snap['title'];settings=snap.get('settings',{})
    else:items=basket_questions(b);title=b['name'];settings=b.get('settings',{})
    if not items:raise HTTPException(422,'请先添加题目')
    from .exports import export_questions
    filename='练习-'+str(identity)+'-'+uuid.uuid4().hex[:8]+('-教师' if teacher else '-学生')+'.'+format
    path=s.EXPORTS/filename
    try:report=export_questions(items,format,teacher,path,s.ASSETS,title,settings=settings)
    except Exception as exc:raise HTTPException(500,'导出失败：'+str(exc))
    return {'download_url':'/api/downloads/'+filename,'filename':filename,'questions':len(items),**report}

@app.get('/api/mistakes')
def mistakes(status:str=''):
    result=s.all_items('mistakes')
    if status:result=[x for x in result if x['status']==status]
    return [dict(x,question=preview_question(required('questions',x['question_id']))) for x in result]
@app.post('/api/mistakes')
def create_mistake(patch:dict):
    qid=int(patch['question_id']);required('questions',qid)
    existing=next((x for x in s.all_items('mistakes') if x['question_id']==qid),None)
    if existing:return existing
    record={'question_id':qid,'cause':str(patch.get('cause','')),'notes':str(patch.get('notes','')),'status':patch.get('status','待复习'),'review_records':[],'created_at':s.now(),'updated_at':s.now()}
    return s.put('mistakes',record,question_id=qid)
@app.get('/api/mistakes/{identity}')
def get_mistake(identity:int):
    record=required('mistakes',identity);return dict(record,question=preview_question(required('questions',record['question_id'])))
@app.patch('/api/mistakes/{identity}')
def edit_mistake(identity:int,patch:dict):
    record=required('mistakes',identity)
    for key in ('cause','notes','status'):
        if key in patch:record[key]=str(patch[key])
    record['updated_at']=s.now();return s.put('mistakes',record,identity)
@app.post('/api/mistakes/{identity}/reviews')
def review_mistake(identity:int,patch:dict):
    record=required('mistakes',identity);record.setdefault('review_records',[]).append({'date':s.now(),'note':str(patch.get('note','')),'status':patch.get('status',record['status'])})
    record['status']=patch.get('status',record['status']);record['updated_at']=s.now();return s.put('mistakes',record,identity)
@app.delete('/api/mistakes/{identity}')
def delete_mistake(identity:int):
    with s.connect() as c:c.execute('DELETE FROM mistakes WHERE id=?',(identity,))
    return {'ok':True}

@app.get('/api/recommendations')
def recommendations(question_id:int,limit:int=12):
    q=required('questions',question_id);result=[]
    fingerprint=lambda value: re.sub(r'<[^>]+>|\s+','',value.get('stem_html',''))
    original_fingerprint=fingerprint(q)
    for item in s.all_items('questions'):
        if item['id']==question_id:continue
        shared_k=set(q['knowledge'])&set(item['knowledge']);shared_m=set(q['methods'])&set(item['methods']);delta=abs(q['difficulty']-item['difficulty'])
        score=4*len(shared_k)+3*len(shared_m)+(2 if delta==0 else 1 if delta==1 else 0)
        if shared_k and fingerprint(item)!=original_fingerprint:
            reason=[]
            if shared_k:reason.append('相同知识点：'+'、'.join(sorted(shared_k)))
            if shared_m:reason.append('相同方法：'+'、'.join(sorted(shared_m)))
            reason.append('难度'+('相同' if delta==0 else '差'+str(delta)+'级'))
            result.append(dict(item,recommendation_reason='；'.join(reason),recommendation_score=score))
    result.sort(key=lambda x:(-x['recommendation_score'],x['id']))
    unique=[];seen=set()
    for item in result:
        signature=fingerprint(item)
        if signature not in seen:
            seen.add(signature);unique.append(item)
    result=unique
    selected=result[:min(50,max(1,limit))]
    groups={'巩固':[],'同类':[],'提升':[]}
    for item in selected:
        category='巩固' if item['difficulty']<q['difficulty'] else '提升' if item['difficulty']>q['difficulty'] else '同类'
        item['preview_question_type']=derive_question_type(item)
        item['recommendation_group']=category;groups[category].append(item)
    return {'items':selected,'groups':groups,'total':len(result),'message':'同知识点题按方法与难度匹配；已排除相同题干与重复推荐。请先标注知识点。'}

def job_update(identity,**patch):
    current=s.get('jobs',identity);current.update(patch);current['updated_at']=s.now();return s.put('jobs',current,identity)
def run_job(identity):
    job=required('jobs',identity);job_update(identity,status='running',progress=0,error='')
    last=[0]
    def progress(percent,message):
        if percent==100 or time.monotonic()-last[0]>0.5:
            last[0]=time.monotonic();job_update(identity,progress=percent,message=message)
    try:
        if job['type'] == 'import_html':
            result=import_html(job['request']['path'],progress)
        elif job['type'] == 'source_preview':
            result=source_updates.prepare(job['request']['path'],progress)
        else: raise ValueError('不支持此本地任务类型')
        job_update(identity,status='completed',progress=100,message='来源预览完成，尚未更新题库' if job['type']=='source_preview' else '导入完成',result=result)
    except Exception as exc:
        job_update(identity,status='failed',error=str(exc)[:2000],message='任务失败，可重试')

def new_job(kind,request):
    job=s.put('jobs',{'type':kind,'status':'queued','progress':0,'message':'排队中','request':request,'result':None,'error':'','created_at':s.now(),'updated_at':s.now()});pool.submit(run_job,job['id']);return job
@app.post('/api/packages/preview')
async def package_preview(file:UploadFile=File(...)):
    raw=await file.read(512*1024*1024+1)
    if len(raw)>512*1024*1024:raise HTTPException(422,'数据包超过512MB')
    result=package_import.preview(raw)
    # Do not decorate the cached local records used by package application.
    return {**result,'changes':[{**change,**{key:preview_question(change[key])
            for key in ('local','incoming') if change.get(key)}} for change in result.get('changes',[])]}

@app.post('/api/packages/apply')
def package_apply(patch:dict):
    token=patch.get('preview_id');incoming=patch.get('use_incoming',[])
    if not isinstance(token,str) or not isinstance(incoming,list) or not all(isinstance(key,str) for key in incoming):raise HTTPException(422,'预览编号或新版选择无效')
    return package_import.apply(token,incoming,backup_archive)

@app.get('/api/catalog')
def source_catalog():return package_import.catalog()

@app.get('/api/originals/{course_id}/{original_id}')
def original_pdf(course_id:str,original_id:str):
    from .originals import find_original, read_original
    metadata=find_original(course_id,original_id)
    if metadata is None:raise HTTPException(404,'该资料未提供原PDF')
    try:raw=read_original(metadata)
    except (OSError,ValueError) as error:raise HTTPException(409,'原PDF校验失败：'+str(error))
    filename=Path(metadata['title']).name
    if not filename.lower().endswith('.pdf'):filename+='.pdf'
    return Response(raw,media_type='application/pdf',headers={'Content-Disposition':"attachment; filename*=UTF-8''"+quote(filename),'ETag':'"'+metadata['sha256']+'"'})

@app.post('/api/catalog/export')
def catalog_export(patch:dict):
    settings=patch.get('settings',{})
    if not isinstance(settings,dict):raise HTTPException(422,'导出设置无效')
    mode=settings.get('space_mode','auto')
    if mode not in ('auto','manual'):raise HTTPException(422,'答题空间模式无效')
    settings={'space_mode':mode,'answer_space':answer_space_value(settings.get('answer_space',3))}
    ids=patch.get('question_ids',[]);fmt=patch.get('format','html')
    if not isinstance(ids,list) or not ids or not all(type(value) is int and value>0 for value in ids):raise HTTPException(422,'请选择有效题目')
    if fmt not in ('html','pdf','docx'):raise HTTPException(422,'目录导出格式须为html/pdf/docx')
    items=[required('questions',identity) for identity in dict.fromkeys(ids)]
    from .exports import export_questions
    from .export_naming import catalog_title, download_stem
    title=str(patch.get('title') or catalog_title(items))[:200]
    filename=download_stem(title)+'.'+fmt
    token=uuid.uuid4().hex
    path=s.EXPORTS/token/filename
    try:report=export_questions(items,fmt,bool(patch.get('teacher',False)),path,s.ASSETS,title,settings)
    except Exception as exc:raise HTTPException(500,'导出失败：'+str(exc))
    return {'download_url':'/api/downloads/'+token+'/'+quote(filename),'filename':filename,'questions':len(items),**report}
@app.get('/api/jobs')
def jobs():return [job for job in s.all_items('jobs') if job.get('type') in ('import_html','source_preview')]
@app.get('/api/jobs/{identity}')
def get_job(identity:int):
    job=required('jobs',identity)
    if job.get('type') not in ('import_html','source_preview'):raise HTTPException(404,'记录不存在')
    return job
@app.post('/api/jobs/{identity}/retry')
def retry(identity:int):
    job=get_job(identity)
    if job['status'] not in ('failed','completed'):raise HTTPException(409,'任务当前不可重试')
    job_update(identity,status='queued',progress=0);pool.submit(run_job,identity);return required('jobs',identity)
@app.get('/api/content/template')
def content_template(question_ids:str=''):
    from fastapi.responses import JSONResponse
    result=content_exchange.template(question_ids)
    return JSONResponse(result,headers={'Content-Disposition':'attachment; filename="math-bank-content.json"'})
@app.post('/api/content/preview')
async def content_preview(file:UploadFile=File(...)):
    raw=await file.read(content_exchange.MAX_BYTES+1)
    return content_exchange.preview(raw,normalized_question)
@app.post('/api/content/apply')
def content_apply(patch:dict):return content_exchange.apply_preview(patch,normalized_question)

def backup_archive():
    name='数学题库备份-'+time.strftime('%Y%m%d-%H%M%S')+'-'+uuid.uuid4().hex[:6]+'.zip';path=s.EXPORTS/name
    temporary=s.EXPORTS/('backup-db-'+uuid.uuid4().hex+'.sqlite3')
    with s.connect() as source,closing(sqlite3.connect(temporary)) as target:source.backup(target)
    try:
        with zipfile.ZipFile(path,'w',zipfile.ZIP_DEFLATED) as archive:
            archive.writestr('manifest.json',json.dumps({'format':'math-bank-backup','version':1,'created_at':s.now(),'excludes':['private','exports']},ensure_ascii=False));archive.write(temporary,'bank.sqlite3')
            for asset in s.ASSETS.iterdir():
                if asset.is_file():archive.write(asset,'assets/'+asset.name)
            for original in (s.DATA/'originals').glob('*.pdf.gz'):
                if original.is_file():archive.write(original,'originals/'+original.name,compress_type=zipfile.ZIP_STORED)
    finally:temporary.unlink(missing_ok=True)
    return {'download_url':'/api/downloads/'+name,'filename':name}
@app.post('/api/backup')
def backup():return backup_archive()
@app.post('/api/restore')
async def restore(file:UploadFile=File(...)):
    if any(j['status'] in ('running','queued') for j in s.all_items('jobs')):raise HTTPException(409,'请等待进行中的任务完成再恢复')
    temp=s.DATA/('restore-'+uuid.uuid4().hex);temp.mkdir();path=temp/'input.zip'
    try:
        with path.open('wb') as out:
            while chunk:=await file.read(1024*1024):out.write(chunk)
        with zipfile.ZipFile(path) as archive:
            names=archive.namelist()
            if not {'manifest.json','bank.sqlite3'}<=set(names):raise ValueError('不是有效题库备份')
            manifest=json.loads(archive.read('manifest.json'))
            if manifest.get('format')!='math-bank-backup':raise ValueError('备份格式不支持')
            if sum(info.file_size for info in archive.infolist())>4*1024**3:raise ValueError('备份解压后超过4GB')
            for name in names:
                if name not in ('manifest.json','bank.sqlite3') and not re.fullmatch(r'(?:assets/[0-9a-f]{64}\.(png|jpg|gif|webp|svg)|originals/[0-9a-f]{64}\.pdf\.gz)',name):raise ValueError('备份包含不安全路径')
                target=(temp/name).resolve()
                if not target.is_relative_to(temp.resolve()):raise ValueError('备份路径越界')
            archive.extractall(temp)
        with closing(sqlite3.connect(temp/'bank.sqlite3')) as candidate:
            candidate.execute('PRAGMA trusted_schema=OFF')
            if candidate.execute('PRAGMA integrity_check').fetchone()[0]!='ok':raise ValueError('备份数据库校验失败')
            tables={r[0] for r in candidate.execute("SELECT name FROM sqlite_master WHERE type='table'")}
            if not {'questions','baskets','snapshots','mistakes','jobs','settings'}<=tables:raise ValueError('备份数据表缺失')
            if candidate.execute("SELECT COUNT(*) FROM sqlite_master WHERE type IN ('trigger','view')").fetchone()[0]:raise ValueError('备份包含不允许的数据触发器')
            from .originals import read_original, validate_pdf
            if 'datasets' in tables:
                for row in candidate.execute('SELECT payload FROM datasets'):
                    for metadata in json.loads(row[0]).get('originals',[]):
                        validate_pdf(read_original(metadata,data_dir=temp))
            from .question_content import validate_question_content
            for row in candidate.execute('SELECT payload FROM questions'):
                validate_question_content(json.loads(row[0]),temp/'assets')
            for row in candidate.execute('SELECT payload FROM snapshots'):
                for question in json.loads(row[0]).get('questions',[]):
                    validate_question_content(question,temp/'assets')
            candidate.commit()
        if (temp/'assets').exists():
            from .importer import asset_bytes
            for asset in (temp/'assets').iterdir():
                raw=asset.read_bytes()
                if hashlib.sha256(raw).hexdigest()!=asset.stem or asset_bytes(raw)!=asset.suffix:raise ValueError('素材哈希或格式校验失败')
        previous=backup_archive()
        with s.LOCK:
            shutil.copy2(temp/'bank.sqlite3',s.DB)
            if (temp/'assets').exists():
                for asset in (temp/'assets').iterdir():shutil.copy2(asset,s.ASSETS/asset.name)
            if (temp/'originals').exists():
                (s.DATA/'originals').mkdir(exist_ok=True)
                for original in (temp/'originals').iterdir():shutil.copy2(original,s.DATA/'originals'/original.name)
            s.init();content_exchange.PREVIEWS.clear();source_updates.PREVIEWS.clear();package_import.PREVIEWS.clear()
        return {'ok':True,'message':'恢复完成；原数据已自动备份','previous_backup':previous}
    except Exception as exc:raise HTTPException(422,'恢复失败：'+str(exc))
    finally:shutil.rmtree(temp,ignore_errors=True)

@app.get('/api/downloads/{filename}')
def download(filename:str):
    path=s.EXPORTS/Path(filename).name
    if not path.is_file():raise HTTPException(404,'导出文件不存在')
    return FileResponse(path,filename=path.name)

@app.get('/api/downloads/{token}/{filename}')
def named_download(token:str,filename:str):
    if not re.fullmatch(r'[0-9a-f]{32}',token) or Path(filename).name!=filename:
        raise HTTPException(404,'导出文件不存在')
    path=s.EXPORTS/token/filename
    if not path.is_file():raise HTTPException(404,'导出文件不存在')
    return FileResponse(path,filename=filename)

app.mount('/assets',StaticFiles(directory=s.ASSETS),name='assets')
DIST=s.ROOT/'frontend'/'dist'
if DIST.is_dir():app.mount('/',StaticFiles(directory=DIST,html=True),name='frontend')
