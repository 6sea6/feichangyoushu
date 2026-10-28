from pathlib import Path
import subprocess,json,time,sys,hashlib,zipfile,io
from PIL import Image
W=Path(__file__).parent
NODE=r'C:\Users\MSI-NB\.cache\codex-runtimes\codex-primary-runtime\dependencies\node\bin\node.exe'
BRIDGE=W/'native-bridge.cjs'
OUT=Path(r'D:\实验\1\题库数据包\第9周周末作业')

def ipc(obj,name=None):
    f=W/'ipc.json';f.write_text(json.dumps(obj,ensure_ascii=False),encoding='utf-8')
    result=subprocess.run([NODE,str(BRIDGE),str(f)],capture_output=True,text=True,encoding='utf-8',check=True)
    d=json.loads(result.stdout.strip())
    if name:(W/name).write_text(json.dumps(d,ensure_ascii=False,indent=2),encoding='utf-8')
    return d
def completed(name):
    start=time.monotonic()
    while True:
        d=ipc({'poll':True})
        if not d.get('pending'):
            if not d.get('ok'):raise RuntimeError(d)
            (W/name).write_text(json.dumps(d['value'],ensure_ascii=False,indent=2),encoding='utf-8')
            print(name, 'completed',flush=True)
            return d['value']
        if time.monotonic()-start>180:raise TimeoutError(name)
        time.sleep(.5)
def dialog_op(command,args,target,title,name):
    ipc({'command':command,'args':args,'start':True})
    subprocess.run(['powershell','-NoProfile','-ExecutionPolicy','Bypass','-File',str(W/'file-dialog.ps1'),'-Target',str(target),'-Title',title],capture_output=True,check=True)
    return completed(name)
def export(source,fmt,target,name):
    if (W/name).exists():return json.loads((W/name).read_text(encoding='utf-8'))
    titles={'html':'保存离线课堂 HTML','docx':'保存可编辑 Word 文件','pdf':'保存 PDF 试卷'}
    return dialog_op('export_start',{'request':{'source':source,'format':fmt,'teacher':False}},target,titles[fmt],name)

mode=sys.argv[1]
if mode in ('first','first-resume'):
    if mode=='first-resume':completed('catalog-html-result.json')
    previous=ipc({'command':'tasks_list'})
    pdf_task=next(t for t in previous if t.get('kind')=='export' and t.get('request',{}).get('format')=='pdf' and t.get('status')=='succeeded')
    (W/'catalog-pdf-result.json').write_text(json.dumps({'persisted_native_task':pdf_task,'saved_path':str(OUT/'第9周周末作业.pdf'),'source_revision':ipc({'command':'app_info'})['source_revision']},ensure_ascii=False,indent=2),encoding='utf-8')
    source={'kind':'catalog','question_ids':list(range(1,26))}
    for fmt in ['html','docx']:export(source,fmt,OUT/('第9周周末作业.'+fmt),'catalog-'+fmt+'-result.json')
    ipc({'command':'catalog_get'},'catalog-first.json')
    questions=[ipc({'command':'question_get','args':{'id':i}}) for i in range(1,26)]
    (W/'questions-first.json').write_text(json.dumps(questions,ensure_ascii=False,indent=2),encoding='utf-8')
    basket=ipc({'command':'baskets_create','args':{'patch':{'name':'第9周代表题验收','question_ids':[2,6,17,21,24,25],'settings':{'space_mode':'auto','answer_space':3}}}},'basket-created.json')
    (W/'basket').mkdir(exist_ok=True)
    for fmt in ['html','pdf','docx']:export({'kind':'basket','basket_id':basket['id']},fmt,W/'basket'/('代表题.'+fmt),'basket-'+fmt+'-result.json')
    dialog_op('original_download',{'courseId':'g8-semester1-week9-20261026','originalId':'week9-original-pdf'},W/'downloaded-original.pdf','保存原始 PDF','original-first-result.json')
    dialog_op('backup_create',{},W/'workspace-backup.zip','保存工作区备份','backup-result.json')
    ipc({'command':'app_exit'})
elif mode=='restore':
    preview=dialog_op('backup_restore_preview',{},W/'workspace-backup.zip','选择工作区备份','restore-preview.json')
    applied=ipc({'command':'backup_restore_apply','args':{'previewId':preview['preview_id']}},'restore-apply.json')
    ipc({'command':'catalog_get'},'catalog-restored.json')
    questions=[ipc({'command':'question_get','args':{'id':i}}) for i in range(1,26)]
    (W/'questions-restored.json').write_text(json.dumps(questions,ensure_ascii=False,indent=2),encoding='utf-8')
    assert questions==json.loads((W/'questions-first.json').read_text(encoding='utf-8'))
    dialog_op('original_download',{'courseId':'g8-semester1-week9-20261026','originalId':'week9-original-pdf'},W/'restored-original.pdf','保存原始 PDF','original-restored-result.json')
    ipc({'command':'app_exit'})
    source=Path(r'C:\Users\MSI-NB\Downloads\初二数学第一学期第9周周末作业.pdf').read_bytes()
    assert source==(W/'downloaded-original.pdf').read_bytes()==(W/'restored-original.pdf').read_bytes()
    z=zipfile.ZipFile(OUT/'第9周周末作业.zip');m=json.loads(z.read('manifest.json'))
    allowed={'manifest.json'}|{a['file'] for a in m['assets']}|{o['file'] for o in m['originals']}
    assert set(z.namelist())==allowed
    assert z.read(m['originals'][0]['file'])==source
    assets={a['id']:a for a in json.loads((W/'assets.json').read_text(encoding='utf-8'))}
    for a in m['assets']:
        record=assets[a['id']];assert record['approvedRevision']==record['candidateRevision']==a['approved_revision']
        original=Image.open(record['candidate']);packed=Image.open(io.BytesIO(z.read(a['file'])))
        assert original.size==packed.size and original.convert('RGBA').tobytes()==packed.convert('RGBA').tobytes()
        assert original.info.get('icc_profile')==packed.info.get('icc_profile')
    report={'questions':len(questions),'stable_question_records_roundtrip':True,'catalog_roundtrip':json.loads((W/'catalog-first.json').read_text(encoding='utf-8'))==json.loads((W/'catalog-restored.json').read_text(encoding='utf-8')),'original_sha256':hashlib.sha256(source).hexdigest(),'original_roundtrip_bytes_equal':True,'approved_assets_pixel_icc_equal':len(m['assets']),'zip_whitelist_valid':True,'first_import_new':json.loads((W/'import-first.json').read_text())['new'],'repeat_import_new':json.loads((W/'import-repeat.json').read_text())['new']}
    assert report['catalog_roundtrip']
    (W/'publication-check.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps(report),flush=True)
