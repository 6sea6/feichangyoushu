from pathlib import Path
import json,hashlib
W=Path('制作/测试-20261030');a=json.loads((W/'assets.json').read_text(encoding='utf-8'));m=json.loads((W/'manifest.json').read_text(encoding='utf-8'));q=[q for l in m['chapters'][0]['lessons'] for s in l['sections'] for q in s['questions']]
assert len(q)==175 and len({x['source_key'] for x in q})==175
assert len(a)==60 and all(x['selfCheck']=='passed' and x['userApproval']=='pending' for x in a)
assert all(p[0]['title']=='测试' and p[0]['kind']=='course' for p in m['catalog']['paths'].values())
assert all(Path(f['src']).is_file() for x in q for p in x['pages'] for f in p['figures'])
report={'sources':7,'source_pages':28,'questions':175,'question_counts':[25]*7,'stable_source_keys':175,'figures':60,'figure_self_checks_passed':60,'figure_user_approval':'pending','catalog_root':{'id':'math-tests','title':'测试','kind':'course'},'originals_sha256':{x['title']:hashlib.sha256(Path(x['src']).read_bytes()).hexdigest() for x in m['originals']},'checks':'仅来源清点、正文字符、稳定身份、目录归属、素材引用和逐图核对；未执行导入、重复导入、备份恢复或三格式导出测试.','release':'等待题图批准；尚未生成发布ZIP；未声称排版导出通过.'}
(W/'制作记录.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8');print('minimal content checks passed; awaiting image approval')
