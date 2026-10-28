from pathlib import Path
import json,copy
root=Path(__file__).resolve().parent
svg='<svg xmlns="http://www.w3.org/2000/svg" width="300" height="300"><path d="M20 50L280 80L40 260Z" fill="none" stroke="black" stroke-width="2"/></svg>'
(root/'diagram.svg').write_text(svg,encoding='utf-8')
(root/'assets.json').write_text(json.dumps([{'id':'fixture','candidate':'diagram.svg','candidateRevision':1,'approvedRevision':1,'userApproval':'approved'}]),encoding='utf-8')
def figure(fid,**extra):return {'id':fid,'asset_id':'fixture','src':'diagram.svg','alt':'独立合成题图',**extra}
rows=[f'<p>第{i+1}步：'+('条件与说明需要完整保留，' * 6)+'</p>' for i in range(8)]
rows[0]=rows[0].replace('<p>','<p class="continuation-context">',1)
ordinary={'id':'free-space','number':'5','pages':[{'id':'free-main','html':'<p>测量方案与完整条件说明。</p><p>第一步：先确定参考点。</p><p>第二步：连接对应线段。</p><p>第三步：比较对应长度。</p><p>说明所依据的原理。</p>','figures':[figure('free-figure')]}]}
crowded={'id':'crowded','number':'6','pages':[{'id':'crowded-main','html':''.join(rows),'figures':[figure('crowded-figure')]}]}
maker={'id':'layout-review-fixture','title':'排版复查合成课时','chapters':[{'id':'chapter','title':'合成章','lessons':[{'id':'lesson','title':'合成课时','sections':[{'id':'section','title':'解答题','questions':[ordinary,crowded]}]}]}]}
(root/'candidate.json').write_text(json.dumps(maker,ensure_ascii=False,indent=2),encoding='utf-8')
fixed=copy.deepcopy(maker)
fixed['chapters'][0]['lessons'][0]['sections'][0]['questions'][1]['pages']=[
 {'id':'crowded-main','html':''.join(rows[:4])},
 {'id':'crowded-steps','html':''.join(rows[4:7])},
 {'id':'crowded-continuation','html':rows[0]+rows[7],'figures':[figure('crowded-figure',placement={'x':1120,'y':390,'width':340},layout_revision='ai-reviewed-split-v1')]}]
(root/'reviewed.json').write_text(json.dumps(fixed,ensure_ascii=False,indent=2),encoding='utf-8')
print(root)
