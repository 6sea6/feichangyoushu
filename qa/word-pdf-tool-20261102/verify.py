from pathlib import Path
from PIL import Image,ImageChops
import hashlib,json,subprocess
import pdfplumber,logging
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;R=Q.parents[1]
def load(p):return json.loads(p.read_text('utf-8-sig'))
results={}
for kind,folder,baseline,prefix,count in [('week8','converted-week8',R/'qa/figure-group-center-20261102','wps',4),('grid','converted-grid',R/'qa/week8-rule-audit-20261102','wps-grid',5)]:
 meta=load(next((Q/folder).glob('*.render.json')))
 assert meta['status']=='success'and meta['actual_engine']=='WPS Office'and meta['worker_bitness']==32
 assert not meta['visible_before']and not meta['visible_after']and meta['initial_document_count']==0
 assert meta['source_opened_read_only']and meta['application_quit']
 assert meta['source_sha256_before']==meta['source_sha256_after']==hashlib.sha256(Path(meta['input_docx']).read_bytes()).hexdigest().upper()
 with pdfplumber.open(Q/f'auto-{kind}.pdf')as d:assert len(d.pages)==meta['pages']==count
 for i in range(1,count+1):
  assert ImageChops.difference(Image.open(Q/f'auto-{kind}-{i}.png').convert('RGB'),Image.open(baseline/f'{prefix}-{i}.png').convert('RGB')).getbbox()is None
 results[kind]={'pages':count,'all_pages_pixel_identical_to_manual_wps':True,'equations':meta['equations'],'inline_images':meta['inline_images'],'source_bytes_unchanged':True,'private_hidden_renderer_exited':True}
held=load(Q/'hold-after.json');assert held['documents']==1 and held['read_only']and not held['visible']
timeout_dir=next((Q/'timeout-case').glob('.word-pdf-*'));timeout=load(timeout_dir/'timeout.json');assert timeout['status']=='timeout'and timeout['timeout_seconds']==10
assert not list((Q/'timeout-case').glob('*.pdf'))and not list((Q/'timeout-case').glob('*.render.json'))
assert len(load(Q/'guards.json')['passed'])==3
v={'status':'passed in inspected scope','actual_engine':'WPS Office 12.1.0.29161','conversions':results,'total_pages_pixel_verified':9,'foreign_readonly_document_session_preserved':True,'timeout_cleanup':timeout,'guards':load(Q/'guards.json'),'microsoft_word_tested':False,'desktop_ui_automation_used':False}
(Q/'verification.json').write_text(json.dumps(v,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(v,ensure_ascii=False,indent=2))
