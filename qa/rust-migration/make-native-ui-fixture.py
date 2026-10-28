"""Build only synthetic input for the native UI migration checks."""
import argparse
import hashlib
import json
from pathlib import Path
import zipfile

def personal_inputs(output):
    """One twelve-question maker input used by all personal-edition checks."""
    from PIL import Image, ImageDraw
    import io
    candidates={
        'geometry.svg':b'<svg xmlns="http://www.w3.org/2000/svg" width="360" height="240" viewBox="0 0 360 240"><path d="M30 200L180 30L330 200Z" fill="none" stroke="black" stroke-width="3"/><circle cx="180" cy="140" r="45" fill="none" stroke="black"/></svg>',
        'composite.svg':b'<svg xmlns="http://www.w3.org/2000/svg" width="900" height="600" viewBox="0 0 900 600">'+b''.join(f'<rect x="{20+x*300}" y="{20+y*300}" width="260" height="260" fill="none" stroke="black" stroke-width="3"/><circle cx="{150+x*300}" cy="{150+y*300}" r="80" fill="none" stroke="black"/>'.encode()for y in range(2)for x in range(3))+b'</svg>',
    }
    for name,size,fmt in [('portrait.png',(180,540),'PNG'),('landscape.webp',(640,200),'WEBP')]:
        image=Image.new('RGBA',size,(255,255,255,0));draw=ImageDraw.Draw(image);draw.rectangle((10,10,size[0]-10,size[1]-10),outline='black',width=3);draw.line((10,size[1]-10,size[0]-10,10),fill='black',width=3);raw=io.BytesIO();image.save(raw,fmt,**({'lossless':True,'exact':True}if fmt=='WEBP'else{}));candidates[name]=raw.getvalue()
    folder=output/'approved';folder.mkdir();approvals=[]
    for name,raw in candidates.items():
        (folder/name).write_bytes(raw);approvals.append({'id':name.split('.')[0],'candidate':'approved/'+name,'candidateRevision':1,'approvedRevision':1,'userApproval':'approved'})
    (output/'original.pdf').write_bytes(pdf())
    math=lambda body:'<math xmlns="http://www.w3.org/1998/Math/MathML">'+body+'</math>'
    figure=lambda identity,name,label='':{'id':identity,'asset_id':name.split('.')[0],'src':'approved/'+name,'alt':'固定合成题图','label':label}
    fraction=math('<mfrac><msup><mi>x</mi><mn>2</mn></msup><msqrt><mn>2</mn></msqrt></mfrac>')
    matrix=math('<mfenced open="[" close="]"><mtable><mtr><mtd><mn>1</mn></mtd><mtd><mi>x</mi></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mn>2</mn></mtd></mtr></mtable></mfenced>')
    bodies=[
        '<p>选择正确的结果。</p>'+''.join('<p class="option"><span class="option-label">'+label+'.</span>'+math('<mn>'+str(i)+'</mn>')+'</p>'for i,label in enumerate('ABCD',1)),
        '<p>数列的第ᵢ项为'+math('<msub><mi>a</mi><mi>ᵢ</mi></msub>')+'，结果填在<span class="blank">＿＿＿＿</span>。</p>',
        '<p>从四个图形选项中选择符合条件的一项。</p>',
        '<p>分式与根式：'+fraction+'。矩阵：'+matrix+'。</p><p><b>粗体条件</b>，<i>斜体说明</i>，单位<span data-math-role="unit">cm</span>，变量'+math('<mi>x</mi>')+'。</p>',
        '<p>计算：</p>'+''.join('<p>('+str(i)+')'+math('<mi>x</mi><mo>+</mo><mn>'+str(i)+'</mn>')+'；</p>'for i in range(1,5)),
        '<p>化简：</p><p>(1)'+math(''.join('<mi>x</mi><mo>+</mo>'for _ in range(26))+'<mn>1</mn>')+'；</p><p>(2)'+fraction+'。</p>',
        '<p>根据横向几何图，说明图中的关系并写出计算过程。</p>',
        '<p>三个独立图形属于同一道题。保留图注并按可用纸面共排。</p>',
        '<p>复合图共有两行三列，每一个子图都需要清楚可读。</p>',
        '<p>阅读表格并分步回答。长题允许在正常行之间跨页。</p><table><tr><th>序号</th><th>已知条件</th><th>需要验证的结论</th></tr>'+''.join(f'<tr><td>{i}</td><td>固定合成条件 {i}</td><td>根据数量关系写出推理与说明。</td></tr>'for i in range(1,33))+'</table>',
        '<p>公共条件：在同一个三角形中研究边角关系。</p><p>（1）先说明条件。</p>',
        '<p>这是用于本地编辑、审核答案与冻结快照的原始内容。</p>',
    ]
    questions=[]
    for i,body in enumerate(bodies,1):
        q={'id':f'q{i}','title':f'个人版固定语义样本 {i}','number':str(10+i),'question_type':'选择题'if i in (1,3)else'填空题'if i==2 else'解答题','pages':[{'id':f'p{i}','html':body,'figures':[]}],'knowledge':['固定合成知识点'],'difficulty':3,'answer_html':f'<p>第{i}题的测试答案：{fraction}</p>','answer_reviewed':i in (1,4,12)}
        if i==3:
            q['pages'][0]['layout']='options';q['pages'][0]['figures']=[figure(f'f3-{label}','geometry.svg',label+'.')for label in 'ABCD']
        elif i==7:q['pages'][0]['figures']=[figure('f7','geometry.svg','图一')]
        elif i==8:q['pages'][0]['figures']=[figure('f8a','portrait.png','竖图'),figure('f8b','landscape.webp','横图'),figure('f8c','geometry.svg','几何图')]
        elif i==9:q['pages'][0]['figures']=[figure('f9','composite.svg','复合图')];q['print_layout']={'figures':[{'id':'f9','role':'composite','panel_grid':{'rows':2,'columns':3},'complexity':'standard'}]}
        elif i==11:
            q['pages'][0]['figures']=[figure('f11a','geometry.svg','同一图')];q['pages'].append({'id':'p11-cont','html':'<p>公共条件：在同一个三角形中研究边角关系。</p><p>（2）计算并验证。</p>','figures':[figure('f11b','geometry.svg','同一图')]})
        questions.append(q)
    course={'id':'personal-fixed-12','title':'个人版固定十二题课程','chapters':[{'id':'chapter','title':'合成章','lessons':[]}],'originals':[{'id':'original','title':'固定合成原稿','src':'original.pdf','lesson_ids':['lesson1','lesson2']}]}
    paths={};sources={}
    for lesson_index in range(2):
        lid=f'lesson{lesson_index+1}';lesson={'id':lid,'title':f'第{lesson_index+1}课时','sections':[]}
        for source_index in range(2):
            sid=f'{lid}-source{source_index+1}';chosen=[q for index,q in enumerate(questions)if index//6==lesson_index and index%2==source_index];lesson['sections'].append({'id':sid,'title':'同名栏目','questions':chosen})
            paths[sid]=[{'id':course['id'],'title':course['title'],'kind':'course'},{'id':'chapter','title':'合成章','kind':'chapter'},{'id':lid,'title':lesson['title'],'kind':'lesson'},{'id':lid+'-shared','title':'同名栏目','kind':'section'}];sources[sid]={'id':f'source{source_index+1}','title':'教材练习'if source_index==0 else'补充练习'}
        course['chapters'][0]['lessons'].append(lesson)
    course['catalog']={'source':{'id':'source1','title':'教材练习'},'paths':paths,'section_sources':sources}
    (output/'maker-manifest.json').write_text(json.dumps(course,ensure_ascii=False,indent=2),encoding='utf-8');(output/'asset-approvals.json').write_text(json.dumps(approvals,ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps({'manifest':str(output/'maker-manifest.json'),'approvals':str(output/'asset-approvals.json'),'questions':12,'scope':'one fixed synthetic input; Rust CLI must build the package'},ensure_ascii=False))


def pdf():
    result = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>", b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << >> /Contents 4 0 R >>", b"<< /Length 4 >>\nstream\nq Q\nendstream"]
    for number, body in enumerate(objects, 1):
        offsets.append(len(result))
        result.extend(f"{number} 0 obj\n".encode() + body + b"\nendobj\n")
    xref = len(result)
    result.extend(b"xref\n0 5\n0000000000 65535 f \n")
    for offset in offsets[1:]:
        result.extend(f"{offset:010d} 00000 n \n".encode())
    result.extend(f"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return bytes(result)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--personal", action="store_true")
    args = parser.parse_args()
    output = args.output
    if not output.is_absolute() or not output.is_dir():
        parser.error("output must be an existing independent absolute directory")
    if args.personal:
        personal_inputs(output)
        return
    svg = b'<svg xmlns="http://www.w3.org/2000/svg" width="180" height="120"><rect x="20" y="15" width="120" height="80" fill="none" stroke="#245f4b" stroke-width="2"/><circle cx="80" cy="55" r="30" fill="none" stroke="#245f4b"/></svg>'
    diagram = f"assets/{hashlib.sha256(svg).hexdigest()}.svg"
    raw = pdf()
    original = f"originals/{hashlib.sha256(raw).hexdigest()}.pdf"
    questions = []
    for index in range(1, 5):
        questions.append({"id": f"q{index}", "title": f"独立桌面合成题 {index}", "number": str(10 + index), "pages": [{"id": f"p{index}", "html": f'<p>合成条件 {index}：求 <math xmlns="http://www.w3.org/1998/Math/MathML"><mfrac><msup><mi>x</mi><mn>2</mn></msup><msqrt><mn>2</mn></msqrt></mfrac></math> 的值。</p>', "figures": [{"id": f"f{index}", "asset_id": "diagram", "src": f"/{diagram}", "alt": "独立合成几何图"}]}], "knowledge": ["分式", "几何"], "difficulty": 3, "answer_html": "<p>独立合成答案，仅作测试。</p>"})
    manifest = {"format": "math-bank-course", "version": 2, "course": {"id": "native-ui-synthetic", "title": "桌面入口独立合成课程", "revision": 1}, "chapters": [{"id": "chapter", "title": "第一章", "lessons": [{"id": "lesson", "title": "第一课", "sections": [{"id": "section", "title": "解答题", "question_ids": [q["id"] for q in questions]}]}]}], "questions": questions, "assets": [{"id": "diagram", "file": diagram, "approved_revision": 1}], "originals": [{"id": "original", "title": "独立合成原稿", "file": original, "lesson_ids": ["lesson"]}]}
    target = output / "独立 合成课程.zip"
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("manifest.json", json.dumps(manifest, ensure_ascii=False, separators=(",", ":")))
        archive.writestr(diagram, svg)
        archive.writestr(original, raw)
    print(json.dumps({"fixture": str(target), "sha256": hashlib.sha256(target.read_bytes()).hexdigest(), "questions": 4, "scope": "synthetic input only; no formal data read or modified"}, ensure_ascii=False))


if __name__ == "__main__":
    main()
