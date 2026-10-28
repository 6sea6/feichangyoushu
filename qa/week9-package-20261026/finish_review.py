from pathlib import Path
import json,subprocess,sys,hashlib
W=Path(__file__).parent
REVIEW=Path(r'C:\Users\MSI-NB\.codex\skills\create-touch-math-courseware\scripts\image_review.py')
notes={
 'q1-A':'对照原图核对鼎形外轮廓、中心圆环和竖向白色间隙；保留原有对称关系，无新增标记.',
 'q1-B':'核对上灰下黑的博物馆标志、弯折方向和内部白色缝隙；不改变原标志的对称性判断.',
 'q1-C':'核对四向菱形、回钩及中央菱形的连接与空隙；保留原方向.',
 'q1-D':'核对上方圆形及两侧卷曲图案和下方尖角；保留内部留白和轮廓.',
 'q4':'核对A、B、C、D、E齐全，B、D、C共线；AB、AC、AD、AE、DE均与原图对应.',
 'q5':'核对A、D在上方，底部依次B、F、C、E；AF未新增，原线段AB、AC、DF、DE和底边均完整.',
 'q6':'核对两角并列、O和O′、A′B′E′F′撇号完整；H在弧的交点，OH保留虚线；两角及弧线用途不拆分.',
 'q7':'核对露出的直角三角形两条直角边、斜边和直角标记；灰色遮挡区域保持，未补画被遮挡部分.',
 'q9':'核对C、P、O、B的顺序，射线OA、标记Q和运动箭头；原图C点黑点保留.',
 'q10':'核对A、B、C、D、E、F，D在BC上，E在AD上，F在AB上；BE、EF与原图对应.',
 'q14':'核对实体仪器和几何简图两幅对应；保留P、B、D、C、O、A及滑槽、连接点，组合1×2共同服务三等分角条件.',
 'q15':'以PDF渲染裁片核对A、B、C、D、E、F、G；保留B处弧、F处作图交痕和BF穿过G的关系，未解题添线.',
 'q16':'核对四边形ABCD、AC和BD，D处直角标记完整；无额外延长线和标记.',
 'q20':'核对B、E、F、C共线、两三角形位于直线两侧，A、D字母和全部边完整.',
 'q21':'核对横纵轴-5至5整数网格、原点O及轴箭头；A在(1,1)、B在(4,2)、C在(2,3)，未添加对称图或解答线.',
 'q23':'核对三角形A、B、C的原始边界和标签；没有提前添加尺规作图或证明辅助线.',
 'q24-12':'扩大PDF截取上边界以完整保留顶端b、a，再生成候选；核对图1三条虚线/四等条，图2四块长方形/中心灰色正方形及所有a、b、图号；两图共同服务剪拼关系.',
 'q24-3':'核对梯形ABCD、相交对角线和O点直角标记；主舞台、两侧表演区、观众区及图3文字完整；与第(3)问单独分组.',
}
records=json.loads((W/'assets.json').read_text(encoding='utf-8'))
for record in records:
 name=record['id'].removeprefix('week9-')
 final=W/'final'/('q24-12-v2.png' if name=='q24-12' else name+'.png')
 if not record.get('candidate'):
  subprocess.run([sys.executable,str(REVIEW),'register','--assets',str(W/'assets.json'),'--id',record['id'],'--candidate',str(final),'--method','ai'],check=True,capture_output=True)
 subprocess.run([sys.executable,str(REVIEW),'reviewed','--assets',str(W/'assets.json'),'--id',record['id'],'--notes',notes[name]],check=True,capture_output=True)
subprocess.run([sys.executable,str(W/'make_manifest.py')],check=True,capture_output=True)
subprocess.run([sys.executable,str(REVIEW),'build','--assets',str(W/'assets.json'),'--review-id','g8-week9-images-20261026','--title','第9周周末作业 · 18幅题图对比审核','--output',str(W/'第9周题图审核.html')],check=True)
source=Path(r'C:\Users\MSI-NB\Downloads\初二数学第一学期第9周周末作业.pdf')
records=json.loads((W/'assets.json').read_text(encoding='utf-8'))
report={'stage':'awaiting_user_image_approval','source_pdf':str(source),'source_sha256':hashlib.sha256(source.read_bytes()).hexdigest(),'pages':4,'questions':25,'classroom_pages':31,'image_assets':18,'reviewed_candidates':len([x for x in records if x['selfCheck']=='passed']),'user_approved':len([x for x in records if x.get('userApproval')=='approved']),'runtime':'D:/实验/1/dev-runtime/feichang-math.exe','build_revision':'f7d89cde30fa68066c5c3ee86d4e98aa589939ca5be0199d0dfb0c26890d466b','preflight':['Rust build','Rust validate','isolated Rust import','Rust preview HTML/DOCX/PDF','Edge HTML opened','PDF rendered','WPS COM DOCX rendered'],'text_proof':{'status':'internal only; no question figures; not for publication','pdf_pages':4,'native_omml_count':272,'word_body_images':0,'html_layout':'1280x720 / 1366x768 / 1920x1080 layout-only checks have no overflow errors; legacy audit structural assertions do not match Rust metadata and are not a pass certificate'},'remaining':['Obtain explicit approval for current 18 candidates; do not infer approval from absence in redraw list','Build and validate final ZIP with both required figure flags','Real fresh import, repeated import, original SHA256 recovery, backup and restore to second fresh bank','Catalog HTML/PDF/DOCX and basket exports through normal Rust service','Inspect final printable option-label wrapping found in internal text proof (notably long formula options); correct shared rule if confirmed, not per-question overrides','Actual final HTML screenshots at three sizes, interaction/save/reopen and final PDF/WPS page review'],'touchscreen':'not tested on classroom hardware'}
(W/'制作验收记录.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps({'review':str(W/'第9周题图审核.html'),'candidates':report['reviewed_candidates'],'approved':report['user_approved']},ensure_ascii=False))
