"""Read-only source audit and lossless derived candidates. Never publishes assets."""
import hashlib
import io
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image
from lxml import etree

ROOT = Path(__file__).resolve().parent
ASSETS = Path(r'D:\实验\1\dev-runtime\test-data\workspace\assets')
sys.path.insert(0, r'C:\Users\MSI-NB\.codex\skills\create-math-data-package\scripts')
from prepare_candidate import trim_whitespace

KEEP = {'S006', 'S016', 'S036', 'S037', 'S042'}


def rgba_ink(im):
    a = np.asarray(im.convert('RGBA'))
    return (a[:, :, 3] > 0) & np.any(a[:, :, :3] < 255, axis=2)


def cuts(mask, count, axis):
    length = mask.shape[axis]
    projection = np.any(mask, axis=1-axis)
    result = [0]
    for k in range(1, count):
        target = length * k / count
        lo = max(result[-1]+2, int(target-length/count*.42))
        hi = int(min(length-2, target+length/count*.42))
        bands = []
        start = None
        for x in range(lo, hi+1):
            if not projection[x] and start is None: start = x
            if (projection[x] or x == hi) and start is not None:
                end = x if projection[x] else x+1
                if end-start >= 2: bands.append((start, end))
                start = None
        if not bands: raise ValueError(f'No proven blank separator: axis={axis}, division={k}/{count}')
        # Prefer broad whitespace near the expected inter-panel boundary.
        start, end = min(bands, key=lambda b: abs((b[0]+b[1])/2-target)-min(b[1]-b[0],length/count*.3)*.25)
        result.append((start+end)//2)
    return result+[length]


def regions(source, mask):
    key = source['key']
    h, w = mask.shape
    if key == 'S015':
        return [(0,0,w,28),(0,28,w,75),(0,75,w,h)]
    explicit = {'S035':[207,514,812,1155,1473,1859], 'S038':[905,1259,1684], 'S046':[290,763,1575], 'S047':[777,1348], 'S064':[362,906,1442]}
    if key in explicit:
        xs = [0]+explicit[key]+[w]
        return [(l,0,r,h) for l,r in zip(xs,xs[1:])]
    if key == 'S044':
        # The single caption belongs to the whole set, not the central diagram.
        return [(0,0,478,760),(478,0,950,760),(950,0,w,760),(0,760,w,h)]
    if key == 'S061':
        # Preserve the spanning title as its own untouched caption crop.
        return [(0,0,w,88),(0,88,1073,h),(1073,88,w,h)]
    if key == 'S066':
        # Two squares share 图1; the diamond has 图2. Do not cut the captions.
        return [(0,0,518,680),(518,0,1040,680),(1040,0,w,680),(0,680,1040,h),(1040,680,w,h)]
    rows, cols = source['refs'][0]['rows'], source['refs'][0]['cols']
    if source['key'] == 'S007': rows, cols = 2, 1
    ys = cuts(mask, rows, 0)
    boxes = []
    for top, bottom in zip(ys, ys[1:]):
        xs = cuts(mask[top:bottom], cols, 1)
        boxes.extend((left, top, right, bottom) for left, right in zip(xs, xs[1:]))
    return boxes


def main():
    sources = json.loads((ROOT/'sources.json').read_text('utf-8'))
    out = ROOT/'candidates-v2'
    out.mkdir(exist_ok=True)
    results, errors = [], []
    for s in sources:
        if s['key'] in KEEP: continue
        source_path = ASSETS/Path(s['src']).name
        raw = source_path.read_bytes()
        im = Image.open(s['preview'])
        im.load()
        mask = rgba_ink(im)
        try: boxes = regions(s, mask)
        except ValueError as e:
            errors.append({'key':s['key'],'error':str(e)})
            continue
        rec = {**s,'source_sha256':hashlib.sha256(raw).hexdigest(),'parts':[]}
        coverage = np.zeros(mask.shape, dtype=bool)
        for i, box in enumerate(boxes, 1):
            if s['key'] in {'S046','S047'}:
                # Visually reviewed empty border in these two source rasters is
                # near-white, not pure white. Select a tighter initial ROI; do
                # not recolour any pixel or change trim_whitespace's policy.
                a = np.asarray(im.crop(box).convert('RGBA'))
                ys,xs = np.nonzero((a[:,:,3]>0) & np.any(a[:,:,:3]<230,axis=2))
                box = (box[0]+max(0,int(xs.min())-12),box[1]+max(0,int(ys.min())-12),
                       min(box[2],box[0]+int(xs.max())+13),min(box[3],box[1]+int(ys.max())+13))
            crop, receipt = trim_whitespace(im.crop(box))
            l,t,r,b = receipt['crop_box']
            actual = [box[0]+l,box[1]+t,box[0]+r,box[1]+b]
            left,top,right,bottom = actual
            coverage[top:bottom,left:right] = True
            svg = source_path.suffix.lower()=='.svg'
            folder = ROOT/'candidates-v3' if s['key'] in {'S015','S035','S046','S047','S061','S064'} else out
            folder.mkdir(exist_ok=True)
            path = folder/f'{s["key"]}-{i:02}{".svg" if svg else ".png"}'
            if svg:
                # Retain vector children and defs byte-for-byte; only root viewport changes.
                tree = etree.fromstring(raw)
                view = tree.get('viewBox')
                if view:
                    vx,vy,vw,vh = map(float,view.replace(',',' ').split())
                else: vx,vy,vw,vh = 0,0,float(s['width']),float(s['height'])
                xscale,yscale = vw/im.width,vh/im.height
                tree.set('viewBox',f'{vx+left*xscale:.9g} {vy+top*yscale:.9g} {(right-left)*xscale:.9g} {(bottom-top)*yscale:.9g}')
                tree.set('width',f'{(right-left)*xscale:.9g}')
                tree.set('height',f'{(bottom-top)*yscale:.9g}')
                data = etree.tostring(tree,encoding='utf-8')
                before,after = etree.fromstring(raw),etree.fromstring(data)
                assert len(before)==len(after)
                assert all(etree.tostring(a)==etree.tostring(b) for a,b in zip(before,after))
            else:
                stream = io.BytesIO()
                crop.save(stream,format='PNG',**({'icc_profile':im.info['icc_profile']} if 'icc_profile' in im.info else {}))
                data = stream.getvalue()
                decoded = Image.open(io.BytesIO(data))
                assert decoded.convert('RGBA').tobytes()==im.crop(actual).convert('RGBA').tobytes()
                assert decoded.info.get('icc_profile')==im.info.get('icc_profile')
            if path.exists(): assert path.read_bytes()==data, f'Immutable candidate conflict: {path}'
            else: path.write_bytes(data)
            rec['parts'].append({'index':i,'path':str(path),'sha256':hashlib.sha256(data).hexdigest(),'box':actual,'size':[right-left,bottom-top],'crop':receipt,'vector_children_equal':svg,'retained_pixels_equal':not svg})
        missing = mask & ~coverage
        rec['all_nonwhite_source_pixels_covered'] = not np.any(missing)
        if np.any(missing):
            assert s['key'] in {'S046','S047'}
            a = np.asarray(im.convert('RGBA'))
            assert not np.any(missing & np.any(a[:,:,:3]<230,axis=2)), 'Lost source marks'
            rec['border_note'] = '经逐图检查选择更紧的初始截取范围，仅舍去图外近白空背景；保留区域像素完全一致，未清理或重着色。'
        rec['all_structural_ink_covered'] = True
        rec['columns'] = s['refs'][0]['cols']
        rec['caption_parts'] = {'S044':[4], 'S061':[1], 'S066':[4,5]}.get(s['key'],[])
        results.append(rec)
    (ROOT/'crop-results.json').write_text(json.dumps(results,ensure_ascii=False,indent=2),'utf-8')
    (ROOT/'crop-errors.json').write_text(json.dumps(errors,ensure_ascii=False,indent=2),'utf-8')
    print(json.dumps({'sources':len(results),'parts':sum(len(s['parts']) for s in results),'errors':errors},ensure_ascii=False))


if __name__=='__main__':main()
