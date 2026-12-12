"""Initialize a clean snapshot once, and pack the unclassified complement by chapter."""
import re
import shutil
from collections import Counter
from PIL import Image
from common import *

SOURCE = PROJECT / "dev-runtime/test-data/workspace"
OLD = PROJECT / "qa/v2_expand_200"
CHAPTERS = {15:1, 17:1, 20:2, 21:2, 14:3, 0:4, 16:5, 18:6, 19:7}
DRAW_RE = re.compile(
    r"保留作图痕迹|(?:请|按要求|完成下列)作图|尺规作图[：:,，]|(?:请用|利用)尺规.{0,16}作"
    r"|(?<!能)画出(?!了)|你能画出|绘出|(?:依题意|按要求)补全图形|补画"
    r"|(?:图|网格|方格|坐标系)[中上内](?:分别)?[作画]|(?:请|试)[作画](?:出|一|△|三角形|高|垂线)"
    r"|(?:作|画)(?:出)?(?:△|三角形).{0,12}的高|(?:为边|格纸中)画|(?:画|作).{0,12}(?:边上|边对应)的高|画.{0,8}(?:垂直平分线|对称图形|三角形的高)"
    r"|(?:请|要求|求)作(?:出|等腰|△|一个|一条|线段|垂线)|请.{0,10}标出.{0,8}点"
)
def drawing_task(text):
    # A described construction, a diagram caption, or a recall blank is not a drawing instruction.
    parts = re.split(r"[。；;\n]",text)
    for part in parts:
        if re.search(r"无需补全|根据.{0,10}痕迹|观察.{0,10}痕迹|则.{0,10}度数|步骤如下.{0,12}填|用_+表示|所画|能画出唯一",part):
            continue
        if DRAW_RE.search(part):
            return True
    return False

INSTRUCTION = '本题须配教材级插图：严禁手写 <svg>，请在 answer_html 插图位置放置 <div class="answer-figure"><!--TIKZ:q%s--></div>，并在批次 JSON 顶层 figure_specs 中写明该图的几何构成与标注要求，由本机 LaTeX/TikZ 流程统一绘制。'

def baseline():
    MERGED.mkdir(exist_ok=True)
    for key in ("sidecar","edges"):
        src = OLD/f"v2_merged_492_{key}.json"
        backup = MERGED/f"baseline_492_{key}.json"
        if not backup.exists():
            shutil.copyfile(src, backup)
            backup.chmod(0o444)
        assert digest(src) == digest(backup)
        dest = MERGED/f"v2_merged_{key}.json"
        if not dest.exists():
            shutil.copyfile(src, dest)
    if not (RO/"bank.sqlite3").exists():
        RO.mkdir(exist_ok=True)
        tmp = RO/"backup.partial"
        with closing(sqlite3.connect(f"file:{(SOURCE/'bank.sqlite3').as_posix()}?mode=ro",uri=True)) as src, closing(sqlite3.connect(tmp)) as db:
            src.backup(db)
            db.execute("pragma journal_mode=delete")
        tmp.replace(RO/"bank.sqlite3")

def init_current():
    if (WORK/"baseline_validation.json").exists():
        return
    WS.mkdir(exist_ok=True)
    shutil.copytree(RO/"assets",WS/"assets",dirs_exist_ok=True)
    # A failed bootstrap is retried against a fresh private DB.
    with tempfile.TemporaryDirectory(dir=TMP) as stage:
        staged = Path(stage)/"bank.sqlite3"
        shutil.copyfile(RO/"bank.sqlite3", staged)
        with closing(sqlite3.connect(staged)) as db:
            for name in ("recommendation_feedback","recommendation_edges","solution_drafts","retrieval_profiles"):
                db.execute(f"delete from {name}")
            db.commit()
        checkpoint(Path(stage))
        if (WS/"bank.sqlite3").exists():
            checkpoint(WS)
        staged.replace(WS/"bank.sqlite3")
    result = {}
    for key,cmd in (("sidecar",""),("edges","edges-")):
        p = MERGED/f"baseline_492_{key}.json"
        result[cmd+"validate"] = native(cmd+"validate",WS,"--sidecar",p)
        result[cmd+"import"] = native(cmd+"import",WS,"--sidecar",p)
        checkpoint(WS)
    with closing(sqlite3.connect(f"file:{(WS/'bank.sqlite3').as_posix()}?mode=ro",uri=True)) as db:
        result["counts"] = [db.execute(f"select count(*) from {t}").fetchone()[0] for t in ("retrieval_profiles","recommendation_edges")]
    assert result["counts"] == [492,8775]
    write(WORK/"baseline_validation.json",result)

def pack(w, items, exports):
    dest = wave(w)
    current = dest/"batches"
    staging = dest/"repack"
    if staging.exists():
        shutil.rmtree(staging)
    staging.mkdir()
    manifest = []
    for kind,limit,imgs in (("text",10,0),("img",6,7),("draw",4,6)):
        groups = []
        group = []
        for q in items:
            if ("draw" if q["need_draw"] else "img" if q["images"] else "text") != kind:
                continue
            assert q["n_img"] <= imgs, q
            if len(group)==limit or sum(i["n_img"] for i in group)+q["n_img"]>imgs:
                groups.append(group)
                group = []
            group.append(q)
        if group:
            groups.append(group)
        for group in groups:
            bid = f"b{len(manifest)+1:03d}_{kind}"
            folder = staging/bid
            folder.mkdir(parents=True,exist_ok=True)
            files = [PIPE/"ANSWER_RULES_V2.md"]
            lines = [f"# {w} / {bid}", "逐题核读原始页面、语义文本及对应原图。"]
            questions = []
            for q in group:
                qid = q["qid"]
                e = exports[qid]
                images = []
                for n,name in enumerate(q["images"],1):
                    src = RO/"assets"/name
                    out = folder/f"Q{qid}_{n}.png"
                    if src.suffix.lower()==".svg":
                        shutil.copyfile(WORK/"svg_png"/(src.stem+".png"),out)
                    else:
                        with Image.open(src) as im:
                            im.save(out,"PNG")
                    with Image.open(out) as im:
                        assert im.format=="PNG"
                        im.load()
                    files.append(out)
                    images.append(out.name)
                questions.append({**q,"images":images})
                lines.extend([f"## Q{qid} | {q['question_type']} | {q['source_key']}",
                              f"章节/课时：{q['chapter']} / {q['lesson']}",
                              "原题图："+(", ".join(images) or "无")])
                if q["need_draw"]:
                    lines.append(INSTRUCTION % qid)
                lines.extend([e["source_semantic_text"], "原始页面 HTML"])
                lines.extend("~~~html\n"+pg["html"]+"\n~~~" for pg in e["pages"])
            spec = folder/"questions.md"
            spec.write_text("\n\n".join(lines),encoding="utf8")
            files.append(spec)
            assert len(files)<=10 and all(p.is_file() for p in files)
            manifest.append(dict(batch_id=bid,wave=w,kind=kind,count=len(group),n_images=len(files)-2,
                                 upload_files=[str(f if f==files[0] else current/bid/f.name) for f in files],questions=questions))
    write(staging/"manifest.json", manifest)
    old = dest/"previous_batches"
    if not current.exists() and old.exists():
        old.rename(current)
    if current.exists():
        prior = read(current/"manifest.json")
        if any(current.glob("*/output.json")):
            assert prior==manifest, "Refusing to repack after batch outputs with changed inputs"
            for b in prior:
                for f in b["upload_files"][1:]:
                    assert digest(Path(f))==digest(staging/b["batch_id"]/Path(f).name)
            shutil.rmtree(staging)
        else:
            if old.exists():
                shutil.rmtree(old)
            current.rename(old)
            staging.rename(current)
            shutil.rmtree(old)
    else:
        staging.rename(current)
    write(dest/"selected.json",items)
    return dict(count=len(items), batches=len(manifest), kinds=dict(Counter(b["kind"] for b in manifest)),
                images=sum(b["n_images"] for b in manifest),max_files=max(len(b["upload_files"]) for b in manifest),
                domains=dict(Counter(q["domain"] for q in items)))

def main():
    source = SOURCE/"bank.sqlite3"
    before = [source.stat().st_size,source.stat().st_mtime_ns]
    baseline()
    base = read(MERGED/"baseline_492_sidecar.json")["entries"]
    keys = {e["source_key"] for e in base}
    assert len(keys)==492
    with closing(sqlite3.connect(f"file:{(RO/'bank.sqlite3').as_posix()}?mode=ro",uri=True)) as db:
        rows = [(i,k,json.loads(p)) for i,k,p in db.execute("select id,source_key,payload from questions order by id")]
        nodes = [dict(id=i,**{key:json.loads(p).get(key) for key in ("kind","code","title")})
                 for i,p in db.execute("select id,payload from curriculum_nodes order by id")]
    write(WORK/"curriculum_nodes_all.json",nodes)
    ids = [i for i,k,p in rows if k not in keys]
    assert len(rows)==2160 and len(set(ids))==1668
    # Full asset copy preserves files named by older binding or legacy HTML formats.
    if not (WORK/"baseline_validation.json").exists():
        shutil.copytree(SOURCE/"assets",RO/"assets",dirs_exist_ok=True)
    entries = []
    for i in range(0,len(ids),160):
        out = WORK/"export_chunks"/f"chunk_{i//160+1}.json"
        entries.extend(native_file("export",RO,out,"--ids",",".join(map(str,ids[i:i+160])))["entries"])
    # Native export opens the private snapshot as a workspace and enables WAL.
    checkpoint(RO)
    exp = {e["id"]:e for e in entries}
    assert len(entries)==len(exp)==1668 and set(exp)==set(ids)
    assert len({e["source_key"] for e in entries}-keys)==1668
    write(WORK/"exported_1668.json", {**read(out),"entries":entries})
    for e in [*base,*entries]:
        for path, expected in e["asset_hashes"].items():
            assert digest(RO/"assets"/Path(path).name)==expected,path
    init_current()
    groups = {w:[] for w in WAVES}
    placeholders = []
    for qid,key,p in rows:
        if key in keys:
            continue
        ch = p["chapter"]
        num = 0 if ch=="周末作业" else int(re.match(r"第(\d+)章",ch)[1])
        w = list(WAVES)[CHAPTERS[num]-1]
        plain = p["plain_text"]
        geo = num in (14,15,20,21)
        if not num:
            geo = bool(re.search(r"三角形|平行四边形|∠|全等|对称|勾股|垂直平分|△|折叠|四边形|等腰",plain))
            if (p.get("answer_html") or "").strip():
                placeholders.append(qid)
        e = exp[qid]
        assert e["source_key"]==key
        names = [Path(k).name for k in e["asset_hashes"]]
        pages = "\n".join(pg["html"] for pg in e["pages"])
        names.sort(key=lambda n:pages.find(n) if n in pages else len(pages))
        draw = drawing_task(plain) and (geo or num==0)
        groups[w].append(dict(qid=qid,source_key=key,chapter=ch,lesson=p["lesson"],wave=w,
                             question_type=p["question_type"],domain="geometry" if geo else "algebra",
                             images=names,n_img=len(names),need_draw=draw))
    svgs = {RO/"assets"/n for items in groups.values() for q in items for n in q["images"] if n.lower().endswith(".svg")}
    render(sorted(svgs),WORK/"svg_png")
    index = {}
    for w,items in groups.items():
        assert len(items)==WAVES[w]
        index[w] = {**pack(w,items,exp),"qids":[q["qid"] for q in items]}
        print(w,{k:v for k,v in index[w].items() if k!="qids"},flush=True)
    write(WORK/"waves_index.json",index)
    assert before==[source.stat().st_size,source.stat().st_mtime_ns]
    write(WORK/"pack_check.json",dict(source_size_mtime_ns=before,source_after=[source.stat().st_size,source.stat().st_mtime_ns],
          missing_assets=0,weekend_existing_answers=placeholders,export_count=len(exp)))
if __name__=="__main__":
    with lock(GEMINI_LOCK):
        main()
