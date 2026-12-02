"""Balance measured page tails with one shared gap and individual screenshot sizes."""
import argparse
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED
import os
import re
import shutil
import subprocess

import pypdfium2 as pdfium
from PIL import ImageOps

import template as t

WP = "{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
MM = 25.4/72


def word_attr(el, name):
    return int(el.attrib[t.W+name])


class Report:
    def __init__(self, source):
        self.parts = t.load_parts(source)
        root = t.xml(self.parts[t.BODY])
        sections = list(root.iter(t.W+"sectPr"))
        t.require(len(sections)==1, "Single-section documents only")
        section = sections[0]
        margins = section.find(t.W+"pgMar")
        self.top = word_attr(margins,"top")/20
        self.bottom = word_attr(margins,"bottom")/20
        self.left = word_attr(margins,"left")/20
        self.right = word_attr(margins,"right")/20
        width = word_attr(section.find(t.W+"pgSz"),"w")/20-self.left-self.right
        t.require(not list(root.iter(WP+"anchor")), "Floating drawings need separate layout review")
        self.count = 0
        self.limits = []
        for inline in root.iter(WP+"inline"):
            p = next(inline.iterancestors(t.W+"p"))
            t.require(not t.text_of(p).strip() and len(list(p.iter(WP+"inline")))==1
                      and len(list(inline.iter(A+"xfrm")))==1,
                      "Expected a single standalone picture per paragraph")
            spacing = p.find(t.W+"pPr/"+t.W+"spacing")
            t.require(spacing is not None and not any(t.W+k in spacing.attrib for k in
                      ("afterLines","afterAutospacing")), "Image paragraph needs explicit spacing")
            cell = next(p.iterancestors(t.W+"tc"),None)
            available = width
            if cell is not None:
                cw = cell.find(t.W+"tcPr/"+t.W+"tcW")
                t.require(cw is not None and cw.get(t.W+"type")=="dxa","Unknown image column width")
                available = word_attr(cw,"w")/20
                for side in ["left","right"]:
                    m = cell.find(t.W+"tcPr/"+t.W+"tcMar/"+t.W+side)
                    t.require(m is not None and m.get(t.W+"type")=="dxa","Unknown cell padding")
                    available -= word_attr(m,"w")/20
            ext = inline.find(WP+"extent")
            self.limits.append(min(115,int(100*available*12700/int(ext.get("cx")))))
            self.count += 1
        t.require(self.count and min(self.limits)>=100,"Missing pictures or oversized original")
        styles = t.xml(self.parts["word/styles.xml"])
        sizes = styles.xpath('//w:style[@w:type="paragraph" and @w:default="1"]/w:rPr/w:sz/@w:val',
                             namespaces={"w":t.W[1:-1]})
        if not sizes:
            sizes = styles.xpath('//w:docDefaults/w:rPrDefault/w:rPr/w:sz/@w:val',
                                 namespaces={"w":t.W[1:-1]})
        t.require(sizes,"Document has no explicit normal text size")
        # One em is a conservative cap within a normal single-spaced body line.
        self.cap = int(sizes[0])*10   # twips

    def write(self,path,scales,gap,paragraph_changes=None):
        root = t.xml(self.parts[t.BODY])
        if paragraph_changes:
            paragraphs = t.paragraphs(root)
            for index,(reduction,line) in paragraph_changes.items():
                spacing = paragraphs[index].find(t.W+"pPr/"+t.W+"spacing")
                for side in ("before","after"):
                    if spacing.get(t.W+side) is not None:
                        value = word_attr(spacing,side)
                        spacing.set(t.W+side,str(round(value*(100-reduction)/100)))
                if line:
                    spacing.set(t.W+"line",str(line))
                    spacing.set(t.W+"lineRule","auto")
        for inline,scale in zip(root.iter(WP+"inline"),scales,strict=True):
            for ext in (inline.find(WP+"extent"),next(inline.iter(A+"xfrm")).find(A+"ext")):
                for axis in ("cx","cy"):
                    ext.set(axis,str(round(int(ext.get(axis))*scale/100)))
            p = next(inline.iterancestors(t.W+"p"))
            spacing = p.find(t.W+"pPr/"+t.W+"spacing")
            if gap:
                spacing.set(t.W+"after",str(int(spacing.get(t.W+"after","0"))+gap))
        with ZipFile(path,"w",ZIP_DEFLATED) as z:
            for name,data in self.parts.items():
                z.writestr(name,t.serialize(root) if name==t.BODY else data)


def measure(path, report):
    stats = []
    with pdfium.PdfDocument(path) as pdf:
        for page in pdf:
            width,height = page.get_size()
            text = "".join(page.get_textpage().get_text_bounded().split())
            boxes = [o.get_bounds() for o in page.get_objects() if o.type==3]
            img = page.render(scale=1.5).to_pil()
            area = img.crop((round(report.left/width*img.width),round(report.top/height*img.height),
                             round((width-report.right)/width*img.width),
                             round((height-report.bottom)/height*img.height)))
            ink = ImageOps.grayscale(area).point(lambda v:255 if v<235 else 0).getbbox()
            slack = (area.height-(ink[3] if ink else 0))*height/img.height*MM
            stats.append((slack,text,boxes))
    return stats


def assess(stats, base, report, first, scales, gap, target_mm=5):
    slacks = [round(row[0],2) for row in stats]
    record = dict(scales_pct=scales,gap_pt=gap/20,page_slack_mm=slacks)
    # Keep all rendered text and individual image geometry. Use original caption
    # text occurrences to check that a caption follows its picture on the same page.
    source_text = "".join(row[1] for row in base)
    if (len(stats)>len(base) or len(stats)<first or
        Counter("".join(r[1] for r in stats))!=Counter(source_text)):
        return record,None
    orig = [b for row in base for b in row[2]]
    boxes = [b for row in stats for b in row[2]]
    if len(boxes)!=report.count or len(orig)!=len(boxes):
        return record,None
    for a,b,scale in zip(orig,boxes,scales,strict=True):
        if any(abs((a[i+2]-a[i])*scale/100-(b[i+2]-b[i]))>1.2 for i in (0,1)):
            return record,None
    captions = [re.findall(r"图\d+(?:[-－]\d+)?",row[1]) for row in base]
    if any(len(tags)!=len(r[2]) for tags,r in zip(captions,base)):
        raise ValueError("Caption mapping is ambiguous; review this template separately")
    ordered = sum(captions,[])
    offset = 0
    for row in stats:
        n = len(row[2])
        if ordered[offset:offset+n]!=re.findall(r"图\d+(?:[-－]\d+)?",row[1]):
            return record,None
        offset += n
    overflow = [max(0,v-target_mm) for v in slacks[first-1:-1]]
    target = sum(v>=target_mm for v in slacks[first-1:-1])
    score = (len(stats),target,max(overflow,default=0),round(sum(overflow),2),
             sum(abs(scale-100) for scale in scales),gap)
    record["score"] = score
    return record,score


def render_trials(directory, count):
    host = Path(os.environ["WINDIR"])/"SysWOW64/WindowsPowerShell/v1.0/powershell.exe"
    subprocess.run([str(host), "-NoProfile", "-NonInteractive", "-STA", "-ExecutionPolicy",
                    "Bypass", "-File", str(t.HERE/"render-trials.ps1"), str(directory)],
                   check=True, timeout=max(120,count*12))


def optimize(source,output,first):
    report = Report(source)
    with t.new_output(output) as stage, TemporaryDirectory(dir=stage.parent) as tmp:
        tmp = Path(tmp)
        initial = t.render(source,stage)
        base = measure(initial,report)
        t.require(1 <= first < len(base),"Expected at least one scored non-final page")
        original = (100,)*report.count
        base_record,best = assess(base,base,report,first,original,0)
        t.require(best is not None,"Cannot verify baseline content")
        records = [base_record]
        seen = {(original,0)}
        winner = (original,0)
        best_stats = base
        dest = stage/"balanced.docx"
        shutil.copyfile(source,dest)

        def search(candidates):
            nonlocal winner,best,best_stats
            with TemporaryDirectory(dir=tmp) as trial:
                trial = Path(trial)
                jobs = []
                for scales,gap in candidates:
                    scales = tuple(min(limit,max(90,n)) for limit,n in zip(report.limits,scales,strict=True))
                    if not 0<=gap<=report.cap or (scales,gap) in seen:
                        continue
                    seen.add((scales,gap))
                    doc = trial/f"trial-{len(seen)}.docx"
                    report.write(doc,scales,gap)
                    jobs.append((doc,scales,gap))
                if not jobs:
                    return
                render_trials(trial,len(jobs))
                for doc,scales,gap in jobs:
                    stats = measure(doc.with_suffix(".pdf"),report)
                    record,score = assess(stats,base,report,first,scales,gap)
                    records.append(record)
                    if score is not None and score<best:
                        winner,best,best_stats = (scales,gap),score,stats
                        shutil.copyfile(doc,dest)
        gaps = [round(report.cap*i/4) for i in range(5)]
        search((original,g) for g in gaps)
        for step in (15,7,3):
            scales,gap = winner
            starts = [0]
            for row in best_stats:
                starts.append(starts[-1]+len(row[2]))
            worst = max(range(first-1,len(best_stats)-1),key=lambda i:best_stats[i][0])
            on_page = list(range(starts[worst],starts[worst+1]))
            previous = range(starts[first-1],starts[worst])
            upcoming = range(starts[worst+1],starts[min(worst+2,len(best_stats))])
            groups = [[i] for i in on_page] + [on_page,previous,upcoming,
                      range(starts[first-1],starts[worst+1])]
            candidates = []
            for group in groups:
                if not group:
                    continue
                for delta in (-step,step):
                    adjusted = tuple(n+delta if i in group else n for i,n in enumerate(scales))
                    candidates.append((adjusted,gap))
            search(candidates)
            search((winner[0],g) for g in set(gaps+[gap+round(report.cap*j/8) for j in (-1,1)]))
        final = t.render(dest,stage/"final")
        chosen,score = assess(measure(final,report),base,report,first,*winner)
        t.require(score==best,"Final render did not reproduce the selected trial")
        t.save_json(stage/"trials.json",dict(source_sha256=t.digest(source),document_sha256=t.digest(dest),
                    first_body_page=first,images=report.count,cap_pt=report.cap/20,
                    max_scales_by_width=report.limits,baseline=base_record,winner=chosen,trials=records))


if __name__=="__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("document",type=Path)
    cli.add_argument("output",type=Path)
    cli.add_argument("--first-body-page",type=int,default=1)
    args = cli.parse_args()
    optimize(args.document.resolve(),args.output,args.first_body_page)
