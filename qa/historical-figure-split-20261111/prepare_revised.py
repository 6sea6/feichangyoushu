"""Prepare the reviewed strong-association scope, without publishing to the library."""
import argparse
import hashlib
import io
import json
import sys
from pathlib import Path

from PIL import Image

ROOT=Path(__file__).resolve().parent
ASSETS=Path(r'D:\实验\1\dev-runtime\test-data\workspace\assets')
OUT=ROOT/'revised'
OUT.mkdir(exist_ok=True)
sys.path.insert(0,r'C:\Users\MSI-NB\.codex\skills\create-math-data-package\scripts')
from prepare_candidate import trim_whitespace
sys.path.insert(0,r'C:\Users\MSI-NB\.codex\skills\create-touch-math-courseware\scripts')
import image_review

SPLIT={
 'S039':'三个小问分别使用图①②③，各图具备独立条件与阴影区域。',
 'S051':'图①→图②是同一次剪拼，保留成对；图③用于独立的第(3)问。',
 'S056':'图(1)用于平移坐标问，图(2)用于面积分割问，无需两图联合取数。',
 'S058':'图1与图2分别服务不同证明小问，各自图形条件完整。',
 'S060':'图1用于基本坐标/证明，图2用于动点面积问题，分别插入对应阅读阶段。',
 'S065':'主图与备用图用途不同，保留各自实例及原图注，独立缩放。',
 'S067':'基本图与扩展作图分别使用，公共条件在题干中完整保留。',
 'S068':'图1是材料示例，图2是后续独立作图网格，按课堂页分配。',
 'S070':'四幅图对应四个独立选项（图1—图4），不属于同一选项内的成对比较。',
 'S071':'图①→图②的剪拼保留整组；图③单独用于第(3)问。',
 'S072':'图①和图②分别用于两个证明小问，独立图形和公共条件均完整。',
 'S073':'A—D是四个不同选项，分别裁分；保留图内黑白棋子和原选项字母。',
 'S074':'图①用于定义示例和第(2)问，图②用于第(1)问，各页只展示所需图。',
}
KEEP_REASONS={
 **dict.fromkeys(['S001','S002','S023','S024'],'全等判定或数量关系需要同时对照两幅三角形。'),
 **dict.fromkeys(['S003','S013','S014','S018','S021','S052'],'角的复制/比较需要已知角、目标角及对应尺规痕迹同时对照。'),
 **dict.fromkeys(['S004','S015','S017'],'同一次尺规作图的已知线段、角和目标载体作为完整输入保留。'),
 **dict.fromkeys(['S005','S006','S007','S008','S026','S027','S028','S029','S030','S031','S032','S033'],'同一选项内部的成对比较图；拆开会破坏选项归属或相对位置/大小比较。'),
 **dict.fromkeys(['S009','S010','S011','S012','S019','S020'],'全等知识表达中的对应边角需要两图同时核对。'),
 'S016':'共享同一基线的连续尺规构造。',
 'S022':'由特殊角推广到一般角的同一构造分类讨论，需要对照。',
 'S025':'同一次网格划分任务的已知例子和补画格，需对照排除旋转/对称重复。',
 **dict.fromkeys(['S034','S035'],'完整规律序列及待填位置，不能拆断顺序和镜像图案的整体含义。'),
 **dict.fromkeys(['S036','S037','S042'],'由箭头连接的折叠、裁剪或剪拼操作链。'),
 **dict.fromkeys(['S038','S040','S044','S047'],'同一拼图任务中的材料种类、尺寸及目标需同时对照。'),
 'S041':'数字竖式与多项式竖式构成直接类比的教学材料。',
 **dict.fromkeys(['S043','S048','S049','S054','S055','S066','S077'],'同一次剪拼的前后状态及面积对应关系，保留整组。'),
 'S045':'同一密度比问题必须同时使用甲、乙两块地的面积。',
 'S046':'材料块与图1/图2拼接结果共同用于验证等式。',
 'S050':'完全平方公式的两种面积表达作为比较材料保留。',
 'S053':'同一个三等分角仪的实物示意与数学抽象相互对应。',
 **dict.fromkeys(['S057','S061'],'同一次统计调查的两幅不完整统计图互补取数，保留共用标题。'),
 'S059':'算筹表示法的示例和待辨认图共同构成解码材料。',
 'S062':'绝对值小于/大于两种解集的并列阅读材料需要对照。',
 'S063':'两幅大正方形共同给出求同一x的尺寸条件。',
 'S064':'格点定义、图②到数轴图④的转换和补画材料构成同一递进阅读任务。',
 'S069':'一道题要求依次辨认三幅折纸图并匹配同一选项中的有序答案。',
 'S075':'第(2)问明确比较第(1)问结论，第(3)问继续改变同一构造条件，保留递进对照。',
 'S076':'同一恒等式的面积分割表达保留整组。',
}

def main():
    sources=json.loads((ROOT/'sources.json').read_text('utf8'))
    crops={s['key']:s for s in json.loads((ROOT/'crop-results.json').read_text('utf8'))}
    old={x['id']:x for x in json.loads((ROOT/'review-assets.json').read_text('utf8'))}
    classification=[];selected=[];items=[];new=[]
    for s in sources:
        key=s['key']
        if key not in SPLIT:
            assert key in KEEP_REASONS,key
            classification.append({'source':key,'action':'keep','reason':KEEP_REASONS[key],'refs':s['refs']})
            continue
        c=crops[key];parts=c['parts']
        if key in {'S051','S071'}:
            first=parts[:2]
            box=[min(p['box'][0] for p in first),min(p['box'][1] for p in first),max(p['box'][2] for p in first),max(p['box'][3] for p in first)]
            source=Image.open(ASSETS/Path(s['src']).name);source.load()
            im,receipt=trim_whitespace(source.crop(box))
            l,t,r,b=receipt['crop_box'];actual=[box[0]+l,box[1]+t,box[0]+r,box[1]+b]
            buf=io.BytesIO();im.save(buf,format='PNG',**({'icc_profile':source.info['icc_profile']} if 'icc_profile' in source.info else {}));raw=buf.getvalue()
            path=OUT/f'{key}-comparison.png'
            if path.exists():assert path.read_bytes()==raw
            else:path.write_bytes(raw)
            assert Image.open(io.BytesIO(raw)).convert('RGBA').tobytes()==source.crop(actual).convert('RGBA').tobytes()
            paired={'index':1,'path':str(path),'sha256':hashlib.sha256(raw).hexdigest(),'box':actual,'size':list(im.size),'panel_grid':{'rows':1,'columns':2},'kept_parts':[1,2]}
            parts=[paired,{**parts[2],'index':2,'kept_parts':[3]}]
            ident=f'{key}-comparison'
            items.append({'id':ident,'original':str(ASSETS/Path(s['src']).name),'lesson':s['refs'][0]['lesson'],'label':f'第{s["refs"][0]["number"]}题 · 强关联子组①②','context':SPLIT[key],'sourceKey':key})
            new.append((ident,path))
            survivor=old[f'{key}-part03'].copy();survivor['context']=SPLIT[key];items.append(survivor)
        else:
            for part in parts:
                x=old[f'{key}-part{part["index"]:02}'].copy();x['context']=SPLIT[key];items.append(x)
        selected.append({**s,'source_sha256':hashlib.sha256((ASSETS/Path(s['src']).name).read_bytes()).hexdigest(),'parts':parts,'reason':SPLIT[key]})
        classification.append({'source':key,'action':'partial' if key in {'S051','S071'} else 'split','reason':SPLIT[key],'refs':s['refs']})
    registry=OUT/'review-assets.json'
    # This one-time creation does not overwrite prior review decisions.
    if not registry.exists():image_review.write(registry,items)
    for ident,path in new:
        d,known=image_review.items_from(registry)
        if not next(x for x in known if x['id']==ident).get('candidate'):
            image_review.register(argparse.Namespace(assets=registry,id=ident,candidate=path,method='crop',prompt_file=None))
    (OUT/'classification.json').write_text(json.dumps(classification,ensure_ascii=False,indent=2),'utf8')
    (OUT/'crop-plan.json').write_text(json.dumps(selected,ensure_ascii=False,indent=2),'utf8')
    print(json.dumps({'retained_sources':len(sources)-len(selected),'changed_sources':len(selected),'new_assets':sum(len(s['parts']) for s in selected),'questions':len({r['question'] for s in selected for r in s['refs']})}))

if __name__=='__main__':main()
