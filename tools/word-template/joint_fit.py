"""Joint page-tail recovery using actual DOCX geometry and the exam engine's cursor."""
import argparse
from collections import Counter
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

import pdfplumber
import picture_balance as pb
import template as t


def engine(*args):
    project = t.HERE.parents[1]
    exe = project/".build/cargo-gnu/debug/examples/template_page_fit.exe"
    sources = [project/"crates/render/examples/template_page_fit.rs",
               *(project/"crates/render/src"/name for name in
                 ("page_fit.rs","layout_spec.rs","page_tail.rs","lib.rs"))]
    if not exe.exists() or any(path.stat().st_mtime > exe.stat().st_mtime for path in sources):
        subprocess.run(["powershell.exe","-NoProfile","-ExecutionPolicy","Bypass","-File",
                        str(t.HERE/"build-planner.ps1")],check=True)
    return json.loads(subprocess.check_output([str(exe),*map(str,args)]))


def layout(doc, pdf, base, page, spec):
    root = t.xml(t.load_parts(doc)[t.BODY])
    paragraphs = t.paragraphs(root)
    changes = {}
    anchors = {}
    spacing_mm = line_mm = 0.
    with pdfplumber.open(pdf) as f:
        here = f.pages[page]
        following = f.pages[page+1]
        printed = following.extract_text_lines()
        images = sorted(following.images,key=lambda im:im["top"])
        if not images or not printed or printed[0]["top"] < images[0]["top"]:
            # The next reading unit is an ordinary text line.
            t.require(printed,"Cannot measure a blank continuation page")
            end = printed[0]["bottom"]
            group_count = 0
            pic_mm = 0.
        else:
            caption = next((l for l in printed if l["top"]>=images[0]["bottom"]-1),None)
            t.require(caption is not None,"Cannot locate next image caption")
            end = caption["bottom"]
            group = [im for im in images if im["top"]<caption["top"] and im["bottom"]<=end]
            group_count = len(group)
            pic_mm = max(im["height"] for im in group)*pb.MM
        lines = here.extract_text_lines()
        text = base[page][1]
        for i,p in enumerate(paragraphs):
            needle = "".join(t.text_of(p).split())
            if not needle:
                continue
            ids = [n for n,row in enumerate(base) if needle in row[1]]
            if len(ids)==1:
                anchors[needle]=ids[0]
            if (needle not in text or ids != [page] or p.getparent().tag!=t.W+"body"
                    or needle.startswith("图") and i and paragraphs[i-1].find(".//"+pb.WP+"inline") is not None
                    or not t.plain(p)
                    or any(p.find(t.W+"pPr/"+t.W+key) is not None for key in ("pStyle","outlineLvl","sectPr"))):
                continue
            sp=p.find(t.W+"pPr/"+t.W+"spacing")
            if sp is None or sp.get(t.W+"lineRule") not in (None,"auto"):
                continue
            ordinary = sum(int(sp.get(t.W+s,"0")) for s in ("before","after"))
            old = int(sp.get(t.W+"line","240"))
            tight = round(spec["tight_line_spacing"]*240)
            if ordinary or old>tight:
                changes[i]=(ordinary,old,tight)
                spacing_mm += ordinary/20*pb.MM
                # Estimate; actual glyph/line widths and pagination are measured again in WPS.
                line_mm += max(0,old-tight)/240*spec["body_font_pt"]*pb.MM*max(1,
                    sum(1 for l in lines if "".join(l["text"].split()) in needle))
        margins = root.find(".//"+t.W+"sectPr/"+t.W+"pgMar")
        top_mm = int(margins.get(t.W+"top"))/20*pb.MM
        bottom_mm = int(margins.get(t.W+"bottom"))/20*pb.MM
        return changes,anchors,dict(body_height_mm=here.height*pb.MM-top_mm-bottom_mm,
                group_height_mm=max(0,end*pb.MM-top_mm), picture_height_mm=pic_mm,
                ordinary_spacing_mm=spacing_mm, estimated_line_saving_mm=line_mm,
                group_count=group_count)


def protected(stats,base,anchors):
    seen=old=0
    for row,original in zip(stats,base):
        seen += len(row[2])
        old += len(original[2])
        if seen<old:
            return False
    # Track text throughout the document, including paragraphs split at a page break.
    # WPS can reorder interleaved table columns. Check cumulative glyph coverage at
    # each boundary rather than assuming a single PDF reading order.
    new_text,old_text=Counter(),Counter()
    for row,original in zip(stats,base):
        new_text.update(row[1])
        old_text.update(original[1])
        if old_text-new_text:
            return False
    cumulative=""
    for i,row in enumerate(stats):
        cumulative += row[1]
        for text,page in anchors.items():
            if page==i and text not in cumulative:
                return False
    return True


def optimize(source,prior,out):
    evidence=t.read_json(prior/"trials.json")
    t.require(t.digest(source)==evidence["source_sha256"] and
              t.digest(prior/"balanced.docx")==evidence["document_sha256"],"Stale previous run")
    report=pb.Report(source)
    spec=engine()
    minimum,maximum=spec["auto_picture_scale_range"]
    target=spec["page_tail_target_mm"]
    report.limits=[min(n,maximum) for n in report.limits]
    scales=tuple(evidence["winner"]["scales_pct"])
    gap=round(evidence["winner"]["gap_pt"]*20)
    t.require(len(scales)==report.count and 0<=gap<=report.cap and
              all(minimum<=scale<=limit for scale,limit in zip(scales,report.limits)),
              "Previous settings exceed the template limits")
    first=evidence["first_body_page"]
    with t.new_output(out) as stage, TemporaryDirectory(dir=stage.parent) as tmp:
        tmp=Path(tmp)
        initial=t.render(prior/"balanced.docx",tmp)
        base=pb.measure(initial,report)
        ref=pb.measure(t.render(source,tmp/"original"),report)
        best_record,best=pb.assess(base,ref,report,first,scales,gap,target)
        t.require(best is not None,"Baseline replay failed")
        def rank(score,cost,no_delay=True):
            return (*score[:4],not no_delay,cost,*score[4:])
        best=rank(best,0)
        winner=(scales,gap,0,False)
        winning_rules={}
        recovered=[]
        tradeoffs={}
        records=[]
        dest=stage/"balanced.docx"
        shutil.copyfile(prior/"balanced.docx",dest)
        body_pages=range(first-1,len(base)-1)
        if not any(base[i][0]>=target for i in body_pages):
            final=t.render(dest,stage/"final")
            checked,_=pb.assess(pb.measure(final,report),ref,report,first,scales,gap,target)
            t.require(checked==best_record,"Final WPS verification failed")
            t.save_json(stage/"joint.json",dict(source_sha256=t.digest(source),document_sha256=t.digest(dest),
                        first_body_page=first,target_mm=target,winner=best_record,wps_trials=[],engine_profile=spec))
            return
        page=max(body_pages,key=lambda i:base[i][0])
        rules,anchors,geometry=layout(source,initial,base,page,spec)
        local_rules=rules.copy()
        steps=engine(geometry["body_height_mm"],base[page][0],geometry["group_height_mm"],
                     geometry["picture_height_mm"],geometry["ordinary_spacing_mm"],geometry["estimated_line_saving_mm"])
        low=spec["max_spacing_reduction_pct"]
        start=sum(len(row[2]) for row in base[:page])
        end=start+len(base[page][2])
        group_end=end+geometry["group_count"]
        seen=set()
        def batch(cases, collect=None):
            nonlocal winner,best,best_record,winning_rules
            with TemporaryDirectory(dir=tmp) as job:
                job=Path(job)
                jobs=[]
                for sizes,g,r,tight in cases:
                    sizes=tuple(min(limit,max(minimum,s)) for limit,s in zip(report.limits,sizes,strict=True))
                    edits={idx:(r if space else 0,limit if old>limit and tight else 0)
                           for idx,(space,old,limit) in rules.items() if (r and space) or (tight and old>limit)}
                    key=(sizes,g,tuple(edits.items()))
                    if key in seen:
                        continue
                    seen.add(key)
                    doc=job/f"case-{len(seen)}.docx"
                    report.write(doc,sizes,g,edits)
                    jobs.append((doc,sizes,g,r,tight,edits))
                if not jobs:
                    return
                pb.render_trials(job,len(jobs))
                for doc,sizes,g,r,tight,edits in jobs:
                    stats=pb.measure(doc.with_suffix(".pdf"),report)
                    record,score=pb.assess(stats,ref,report,first,sizes,g,target)
                    guard=protected(stats,base,anchors)
                    record.update(spacing_pct=r,tight=tight,paragraphs=len(edits),changed_paragraph_ids=sorted(edits),no_delay=guard,
                                  group_recovered=bool(group_end>end and sum(len(row[2]) for row in stats[:page+1])>=group_end))
                    records.append(record)
                    cost=sum(bool(line)+red/100 for red,line in edits.values())
                    if score and stats[:first-1]==base[:first-1] and score[2]<best[2] and score[1]>best[1]:
                        tail_key=tuple(record["page_slack_mm"])
                        point=(rank(score,cost,guard),(sizes,g,r,tight),stats,rules.copy())
                        if tail_key not in tradeoffs or point[0]<tradeoffs[tail_key][0]:
                            tradeoffs[tail_key]=point
                    if collect is not None and score and guard and record["group_recovered"]:
                        collect.append((rank(score,cost),(sizes,g,r,tight),stats,rules.copy()))
                    # Moving content across a natural page break is permitted if
                    # it improves the whole report. Fixed front matter stays intact.
                    if score and stats[:first-1]==base[:first-1] and rank(score,cost,guard)<best:
                        winning_rules=rules.copy()
                        winner,best,best_record=(sizes,g,r,tight),rank(score,cost,guard),record
                        shutil.copyfile(doc,dest)
        # Try recovery in the shared engine's order, plus measured worst-case probes
        # even when the conservative cursor predicts no fit.
        candidates=[]
        probes=[s for s in steps if all(s["fits"])][:2]
        probes.extend(s for s in steps if s["reduction"] in (0,low) and s["scale"] in (100,minimum))
        for step in probes:
            for shrink_here in (False,True):
                sizes=tuple(step["scale"] if end<=i<group_end or (shrink_here and start<=i<end)
                            else s for i,s in enumerate(scales))
                for g in (gap,0):
                    candidates.append((sizes,g,step["reduction"],step["tight"]))
        batch(candidates)
        # Balance against the target using actual room of each image/column.
        cases=[]
        for tight in (False,True):
            for g in sorted({0,gap,report.cap//2,report.cap}):
                for side in ("current","before","both"):
                    sizes=tuple(report.limits[i] if (side in ("current","both") and start<=i<end)
                                else minimum if (side in ("before","both") and i<start)
                                else s for i,s in enumerate(scales))
                    cases.append((sizes,g,low,tight))
        batch(cases)
        # A previous page can release the start of this page without moving any
        # group out of order. Replay the preceding page together with this one.
        if spec["allow_neighbour_borrowing"] and page>first-1:
            previous_rules,_,_=layout(source,initial,base,page-1,spec)
            rules.update(previous_rules)
            cases=[]
            prev_start=start-len(base[page-1][2])
            for g in {0,gap,report.cap//2}:
                for scale in (minimum,(minimum+100)//2,100):
                    sizes=tuple(scale if prev_start<=i<group_end else s for i,s in enumerate(scales))
                    cases.append((sizes,g,low,True))
            batch(cases,recovered)
            # Follow a recovered group into later pages. A valid intermediate can
            # have a worse score while the next page still has a large gap.
            for later in range(page+1,len(base)-1):
                if not recovered:
                    break
                _,(sizes,g,r,tight),checkpoint,rules=min(recovered,key=lambda c:c[0])
                if later>=len(checkpoint)-1:
                    break
                if checkpoint[later][0]<target:
                    continue
                begin=sum(len(row[2]) for row in checkpoint[:later])
                stop=begin+len(checkpoint[later][2])
                after=stop+len(checkpoint[later+1][2])
                cases=[]
                for lo,hi in ((begin,stop),(stop,after),(begin,after),(begin,len(sizes))):
                    for grow in (False,True):
                        changed=tuple((report.limits[i] if grow else minimum) if lo<=i<hi else n
                                      for i,n in enumerate(sizes))
                        for spacing in sorted({g,gap//2,gap}):
                            cases.append((changed,spacing,r,tight))
                # Keep a frontier with this page improved, even if the extra space
                # temporarily moves downstream again. Earlier pages retain their fit.
                frontier=[]
                batch(cases,frontier)
                viable=[c for c in frontier if len(c[2])>later and c[2][later][0]<checkpoint[later][0]
                        and all(new[0]<target or new[0]<=old[0]+0.01
                                for new,old in zip(c[2][first-1:later],checkpoint[first-1:later]))]
                if viable:
                    recovered=[min(viable,key=lambda c:(c[2][later][0]>=target,c[0]))]
            # Restore the preceding page's ordinary typography if it was unnecessary.
            prior_winner=winner
            rules=local_rules
            batch([prior_winner])
            rules=winning_rules or local_rules
        # Fine-tune individual members of the largest image row around the accepted
        # checkpoint, with the global gap and text constraints in force.
        sizes,g,r,tight=winner
        cases=[]
        for i in range(start,end):
            for n in sorted({report.limits[i],sizes[i]+1,sizes[i]+3}):
                changed=list(sizes)
                changed[i]=n
                for line in {False,True}:
                    cases.append((changed,g,r,line))
        batch(cases)
        # Test neighbouring scale choices together. A change that separately pushes
        # one line or caption across a page boundary can work in combination.
        sizes,g,r,tight=winner
        cases=[]
        for local in (minimum,100,maximum):
            for before in (minimum,maximum):
                prior_begin=start-len(base[page-1][2]) if page>first-1 else start
                candidate=tuple(local if start<=i<end else before if prior_begin<=i<start else n
                                for i,n in enumerate(sizes))
                for spacing in {g,max(0,g-12),min(report.cap,g+12),min(report.cap,g+24)}:
                    cases.append((candidate,spacing,r,tight))
        batch(cases)
        # An improved worst page can leave a different page just above target.
        # Tune the pictures on that near-miss page without disturbing the first gain.
        for _,(sizes,g,r,tight),checkpoint,rules in sorted(tradeoffs.values(),key=lambda c:c[0])[:3]:
            near=[i for i in range(first-1,len(checkpoint)-1) if target<=checkpoint[i][0]<2*target]
            for i in near:
                begin=sum(len(row[2]) for row in checkpoint[:i])
                stop=begin+len(checkpoint[i][2])
                cases=[]
                for members in [[k] for k in range(begin,stop)]+[range(begin,stop)]:
                    for delta in (-10,-4,3,7,15):
                        changed=tuple(n+delta if k in members else n for k,n in enumerate(sizes))
                        cases.append((changed,g,r,tight))
                batch(cases)
        rules=winning_rules or local_rules
        # Revert unnecessary text compression and picture deviations against real WPS output.
        sizes,g,r,tight=winner
        cases=[(sizes,g,red,line) for red in {0,r//2,r} for line in {False,tight}]
        for i,n in enumerate(sizes):
            if n!=100:
                restore=list(sizes)
                restore[i]=100
                cases.append((restore,g,r,tight))
        batch(cases)
        final=t.render(dest,stage/"final")
        stats=pb.measure(final,report)
        checked,score=pb.assess(stats,ref,report,first,winner[0],winner[1],target)
        t.require(score and stats[:first-1]==base[:first-1] and checked["page_slack_mm"]==best_record["page_slack_mm"],
                  "Final WPS verification failed")
        t.save_json(stage/"joint.json",dict(source_sha256=t.digest(source),document_sha256=t.digest(dest),
                    first_body_page=first,target_mm=target,page=page+1,baseline_mm=[round(v[0],2) for v in base],geometry=geometry,
                    estimated_shortfall_mm=round(geometry["group_height_mm"]-base[page][0],2),
                    engine_profile=spec,engine_trials=steps,protected_anchors=len(anchors),winner=best_record,
                    wps_trials=records))


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("original",type=Path)
    parser.add_argument("picture_run",type=Path)
    parser.add_argument("output",type=Path)
    a=parser.parse_args()
    optimize(a.original.resolve(),a.picture_run.resolve(),a.output)
