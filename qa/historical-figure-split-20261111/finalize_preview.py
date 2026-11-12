import argparse
import copy
import hashlib
import json
import shutil
import sys
from pathlib import Path

ROOT=Path(__file__).resolve().parent
OUT=ROOT/'revised'
sys.path.insert(0,r'C:\Users\MSI-NB\.codex\skills\create-touch-math-courseware\scripts')
import image_review

OBS={
 'S039':['图①的ABCD、CEFG及斜向阴影完整，保留①。','图②两块正方形和阴影三角形边界完整，保留②。','图③上侧阴影、字母F/G及③完整。'],
 'S051':['①②剪拼作为同一组保留，a/b标注、虚线及中间阴影完整。','独立图③的S₁/S₂、E/D/C/F/G和灰色三角形完整。'],
 'S056':['图(1)坐标轴、P/D及虚线OD完整。','图(2)坐标轴、C/T及虚线AC完整。'],
 'S058':['图1的高CD、角平分线CE和直角标记完整。','图2保留原始直角三角形及图号，未擅自补画待作辅助线。'],
 'S060':['图1的AH直角、点D及AO/BC位置完整。','图2动点P/Q、OC连线及坐标轴完整。'],
 'S065':['主图A/B/C/P、坐标轴和图1完整。','备用图保留独立实例及“备用图”标注，没有冒用主图标签。'],
 'S067':['图(1)的O/A/B/C及两条对角线完整。','图(2)的B/M/C/N外延三角形、坐标轴及图号完整。'],
 'S068':['图1的x−y=1、实心点、虚线网格和所有坐标刻度完整。','图2空白网格、x/y轴及−5到5刻度完整，没有删去待作图区。'],
 'S070':['图1的等弧、交点P及图注完整。','图2多条作图弧、C/P交点与图注完整。','图3的弧与中垂线P标记完整。','图4的虚线三角形、弧及O/A/B/C/D/P标记完整。'],
 'S071':['保留①②剪拼对照，a/b和阴影、图号无缺失，相对像素尺寸不变。','图③的x/y尺寸箭头、A—G及上下灰色三角形完整。'],
 'S072':['图①的F直角、E/G和①完整。','图②的H直角、D到M延长线和②完整。'],
 'S073':['A选项的黑白棋子位置、网格与A完整。','B选项的黑白棋子位置、网格与B完整。','C选项的黑白棋子位置、网格与C完整。','D选项的黑白棋子位置、网格与D完整。'],
 'S074':['定义示例图①的AD分割、A/B/C/D及①完整。','应用图②的AE、ED直角标记及②完整。'],
}

def main():
    crops=json.loads((OUT/'crop-plan.json').read_text('utf8'))
    rows=json.loads((ROOT/'questions-before.json').read_text('utf8'))
    by_id={q['id']:q for q in rows}
    registry=OUT/'review-assets.json';doc,entries=image_review.items_from(registry)
    for entry in entries:
        for ref in entry.get('references',[]):
            q=by_id[ref['question']]
            ref['page']=next(page['id'] for page in q['course_layout'] if any(f['id']==ref['figure'] for f in page.get('figures',[])))
    image_review.write(registry,doc)
    lookup={x['id']:x for x in entries}
    assets=[];per_source={}
    for s in crops:
        key=s['key'];parts=[]
        for i,p in enumerate(s['parts']):
            if key in {'S051','S071'}:rid=f'{key}-comparison' if i==0 else f'{key}-part03'
            else:rid=f'{key}-part{p["index"]:02}'
            entry=lookup[rid];details=image_review.candidate_details(entry,registry.parent)
            raw=Path(details['candidate']).read_bytes();assert hashlib.sha256(raw).hexdigest()==p['sha256']
            image_review.reviewed(argparse.Namespace(assets=registry,id=rid,revision=details['candidateRevision'],notes=OBS[key][i]+' 已逐图放大检查；保留区域与来源像素一致，未插值、未清理线条。'))
            src=f'/assets/{p["sha256"]}.png'
            role='composite' if p.get('panel_grid') else ('grid' if key=='S068' else ('option' if key=='S073' else 'diagram'))
            part={'index':p['index'],'src':src,'crop':p['box'],'role':role}
            if p.get('panel_grid'):part['panel_grid']=p['panel_grid']
            parts.append(part)
            assets.append({'id':rid,'path':details['candidate'],'src':src,'source':s['src'],'crop':p['box']})
        per_source[s['src']]=(s,parts)
    questions=[]
    for qid in sorted({r['question'] for s in crops for r in s['refs']}):
        q=by_id[qid];splits=[]
        for page_index,page in enumerate(q['course_layout']):
            for f in page.get('figures',[]):
                if f['src'] not in per_source:continue
                s,parts=per_source[f['src']];parts=copy.deepcopy(parts)
                # Reviewed page-use data, not a public rule keyed by questions.
                if s['key']=='S051':parts=[parts[0 if page_index==0 else 1]]
                elif s['key']=='S068':parts=[parts[0 if page_index==0 else 1]]
                elif s['key']=='S074':parts=[parts[1 if page_index==1 else 0]]
                splits.append({'id':f['id'],'src':s['src'],'source_size':[s['width'],s['height']],'parts':parts})
        assert splits
        questions.append({'before':q,'patch':{'id':qid,'expected_revision':q.get('revision',1),'changes':{'figure_splits':splits}}})
    plan={'review_assets':str(registry),'font_directory':str(Path(r'D:\实验\1\crates\desktop\resources\fonts')),'assets':assets,'questions':questions}
    (OUT/'maintenance-plan.json').write_text(json.dumps(plan,ensure_ascii=False,indent=2),'utf8')
    image_review.build(argparse.Namespace(assets=registry,output=OUT/'历史题图裁分审核.html',review_id='historical-independent-figures-20261111-revised',title='历史题图裁分审核（强关联保留）',only=None,checks=None,source_html=None,state=None))
    isolated=OUT/'isolated-workspace'
    if not isolated.exists():
        isolated.mkdir();shutil.copy2(ROOT/'inventory.sqlite3',isolated/'bank.sqlite3')
        shutil.copytree(Path(r'D:\实验\1\dev-runtime\test-data\workspace\assets'),isolated/'assets')
    print(json.dumps({'questions':len(questions),'assets':len(assets),'isolated':str(isolated)},ensure_ascii=False))

if __name__=='__main__':main()
