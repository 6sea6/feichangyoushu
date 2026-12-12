import re
from PIL import Image, ImageDraw
from common import *
from answers import collect, MARK, SVG_BLOCK, SVG_START
from tikz_svg_flattener import flatten_tikz_svg

def main():
    w = wave(cli().parse_args().wave)
    rows, needed, _ = collect(w)
    folder = w/"tikz"
    assert read(folder/"needed_figures.json")==needed
    answers = {a["qid"]:a for a in rows}
    wanted = {f["qid"] for f in needed}
    paths = {}
    for task_file in folder.glob("g[0-9]*/tasks.json"):
        group = task_file.parent
        tasks = read(task_file)
        rp = group/"rendered/compile-report.json"
        report = read(rp if rp.exists() else group/"compile-report.json")
        assert report["status"]=="pass" and not report["errors"] and report.get("complete",True)
        evidence = {f["stem"]:f for f in report["figures"]}
        assert set(evidence)=={t["stem"] for t in tasks}
        for t in tasks:
            qid = t["qid"]
            assert qid in wanted and qid not in paths
            html = answers[qid]["answer_html"]
            assert t["answer_html"]==html and t["figure_specs"]==next(f["figure_specs"] for f in needed if f["qid"]==qid)
            stem = f"q{qid}"
            src = group/"rendered"/(stem+".svg")
            assert digest(src)==evidence[stem]["svg_sha256"]
            flat = flatten_tikz_svg(src.read_text(encoding="utf8"))
            out = folder/"flat"/(stem+".svg")
            out.parent.mkdir(exist_ok=True)
            out.write_text(flat,encoding="utf8")
            paths[qid] = out
            # One composite plate per question. Preserve the first indicated position.
            pattern = re.compile(f"{MARK.pattern}|{SVG_BLOCK.pattern}",re.I|re.S)
            hits = list(pattern.finditer(html))
            if hits:
                html = pattern.sub(lambda m:flat if m.start()==hits[0].start() else "",html)
            else:
                html += '<div class="answer-figure">'+flat+'</div>'
            assert len(SVG_START.findall(html))==len(re.findall(r"</svg\s*>",html,re.I))==1 and not MARK.search(html)
            answers[qid]["answer_html"] = html
    assert set(paths)==wanted, "Missing figures"
    pngs = folder/"png"
    render(list(paths.values()),pngs)
    if paths:
        sheet = Image.new("RGB",(1200,260*((len(paths)+3)//4)),"white")
        draw = ImageDraw.Draw(sheet)
        for i,qid in enumerate(sorted(paths)):
            with Image.open(pngs/f"q{qid}.png") as im:
                pic = im.convert("RGBA")
                pic.thumbnail((290,228))
                x,y = i%4*300,i//4*260
                sheet.paste(pic,(x+(300-pic.width)//2,y+23),pic)
                draw.text((x+6,y+4),f"Q{qid}",fill="black")
        sheet.save(folder/"contact_sheet.png")
    assert not any(re.search(r"<!--\s*TIKZ\s*:",a["answer_html"],re.I) for a in rows)
    write(w/"answers_ready.json",{"answers":rows,"batch_outputs":output_hashes(w)})

def output_hashes(w):
    return {b["batch_id"]:digest(w/"batches"/b["batch_id"]/"output.json") for b in read(w/"batches/manifest.json")}

if __name__=="__main__":
    main()
