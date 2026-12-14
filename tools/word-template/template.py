"""Local, file-based Word template commands for an AI caller."""
import argparse
from contextlib import contextmanager
from copy import deepcopy
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED

from lxml import etree as ET

HERE = Path(__file__).resolve().parent
RENDER = HERE.parents[1] / "migration/convert-word-to-pdf.ps1"
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
R = "{http://schemas.openxmlformats.org/package/2006/relationships}"
C = "{http://schemas.openxmlformats.org/package/2006/content-types}"
SPACE = "{http://www.w3.org/XML/1998/namespace}space"
BODY = "word/document.xml"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8-sig"))


def save_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2), encoding="utf-8")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


@contextmanager
def new_output(target):
    target = target.resolve()
    require(not target.exists(), f"Output already exists: {target}")
    target.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=target.parent) as tmp:
        stage = Path(tmp) / "result"
        stage.mkdir()
        yield stage
        stage.rename(target)


def render(doc, directory):
    subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                    "Bypass", "-File", str(RENDER), "-DocumentPath", str(doc),
                    "-OutputDirectory", str(directory)], check=True, stdout=subprocess.DEVNULL)
    pdf = directory / (doc.stem + ".pdf")
    log = directory / (doc.stem + ".render.json")
    evidence = read_json(log)
    evidence["saved_pdf"] = pdf.name
    if doc.parent == directory:
        evidence["input_docx"] = doc.name
    save_json(log,evidence)
    return pdf


def load_parts(path):
    with ZipFile(path) as z:
        require(len(z.namelist()) == len(set(z.namelist())), "Duplicate package entries")
        return {name: z.read(name) for name in z.namelist()}


def xml(data):
    return ET.fromstring(data, ET.XMLParser(resolve_entities=False, no_network=True))


def serialize(node):
    return ET.tostring(node, encoding="UTF-8", xml_declaration=True, standalone=True)


def paragraphs(root):
    return list(root.find(W+"body").iter(W+"p"))


def plain(p):
    return all(c.tag == W+"pPr" or (c.tag == W+"r" and all(
        e.tag in (W+"rPr", W+"t") for e in c)) for c in p)


def text_of(p):
    return "".join(t.text or "" for t in p.iter(W+"t"))


def ordinary_spacer(p):
    """Only body spacers with simple direct formatting, never breaks, fields or artwork."""
    props = p.find(W+"pPr")
    return (p.getparent().tag == W+"body" and plain(p) and not text_of(p).strip()
            and (props is None or all(c.tag in (W+"rPr",W+"spacing",W+"ind",W+"jc")
                                      for c in props))
            and not any(n.tag in (W+"u",W+"bdr",W+"shd",W+"highlight",W+"rStyle",
                                  W+"rPrChange") for n in p.iter()))


def resolve_wps_powershell_host():
    """自动探测 64 位或 32 位 WPS COM 注册视图，返回匹配位数的 Windows PowerShell 路径。"""
    windir = Path(os.environ["WINDIR"])
    is_wow64 = sys.platform == "win32" and bool(os.environ.get("PROCESSOR_ARCHITEW6432"))
    host64 = windir / ("Sysnative" if is_wow64 else "System32") / "WindowsPowerShell/v1.0/powershell.exe"
    host32 = windir / "SysWOW64/WindowsPowerShell/v1.0/powershell.exe"
    try:
        import winreg
    except ImportError:
        return host32
    for wow_flag, host in ((winreg.KEY_WOW64_64KEY, host64), (winreg.KEY_WOW64_32KEY, host32)):
        try:
            with winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, r"KWPS.Application\CLSID", 0, winreg.KEY_READ | wow_flag) as key:
                clsid, _ = winreg.QueryValueEx(key, "")
            with winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, rf"CLSID\{clsid}\LocalServer32", 0, winreg.KEY_READ | wow_flag) as key:
                server, _ = winreg.QueryValueEx(key, "")
            match = re.match(r'^\s*"([^"]+\.exe)"|^\s*(.+?\.exe)(?:\s|$)', server, re.I)
            exe = (match.group(1) or match.group(2)) if match else ""
            if exe and Path(exe).is_file() and host.is_file():
                return host
        except OSError:
            continue
    return host32


def import_template(source, stage):
    baseline = stage / "template.docx"
    suffix = source.suffix.lower()
    require(suffix in (".doc", ".docx"), "Expected DOC or DOCX")
    original_hash = digest(source)
    legacy = suffix == ".doc"
    if legacy:
        copy = stage / "legacy.doc"
        shutil.copyfile(source, copy)
        host = resolve_wps_powershell_host()
        subprocess.run([str(host), "-NoProfile", "-NonInteractive", "-STA", "-ExecutionPolicy",
                        "Bypass", "-File", str(HERE/"import-legacy.ps1"), str(copy), str(baseline)],
                       check=True, timeout=120)
        require(digest(copy) == original_hash, "Legacy source copy changed")
        converted = render(baseline, stage)
        import pypdfium2 as pdfium
        with pdfium.PdfDocument(stage/"legacy.pdf") as a, pdfium.PdfDocument(converted) as b:
            require(len(a) == len(b), "DOC conversion changed pagination")
            for i in range(len(a)):
                left = a[i].render(scale=1.5).to_pil()
                right = b[i].render(scale=1.5).to_pil()
                require(left.size == right.size and left.tobytes() == right.tobytes(),
                        f"DOC conversion changed page {i+1}")
    else:
        shutil.copyfile(source, baseline)
        require(digest(baseline) == original_hash, "Copy changed during import")
    require(digest(source) == original_hash, "Source changed during import")
    root = xml(load_parts(baseline)[BODY])
    items = []
    for i,p in enumerate(paragraphs(root)):
        row = next(p.iterancestors(W+"tr"),None)
        height = None if row is None else row.find(W+"trPr/"+W+"trHeight")
        items.append({"id":i, "text":text_of(p), "plain":plain(p), "in_table":row is not None,
                      "ordinary_spacer":ordinary_spacer(p),
                      "row_height_rule":height.get(W+"hRule") if height is not None else None})
    save_json(stage/"inventory.json", {"template_sha256": digest(baseline),
              "source_sha256": original_hash, "legacy_visual_match": legacy,
              "paragraphs": items})


def inline_edit(p, start, old, new):
    require(plain(p), "Inline changes require an ordinary text paragraph")
    require(isinstance(start,int) and 0 <= start <= len(text_of(p)) and
            text_of(p)[start:start+len(old)] == old, "Text range differs from template")
    require(not any(c in new for c in "\r\n\t"), "Use multiple blocks for multiline text")
    nodes = list(p.iter(W+"t"))
    if not nodes:
        nodes = [ET.SubElement(ET.SubElement(p,W+"r"),W+"t")]
    end = start + len(old)
    pos = 0
    inserted = False
    for node in nodes:
        s = node.text or ""
        stop = pos + len(s)
        if start <= stop and end >= pos:
            left = max(0,start-pos)
            right = max(0,end-pos)
            middle = "" if inserted else new
            replacement = s[:left] + middle + s[right:]
            if replacement != s:
                node.text = replacement
                node.set(SPACE,"preserve")
            inserted = True
        pos = stop


def block(text, style_source):
    p = ET.Element(W+"p")
    # An answer can reuse a blank slot's styling without inheriting question numbering.
    if not text_of(style_source) and style_source.find(W+"pPr") is not None:
        props = deepcopy(style_source.find(W+"pPr"))
        for tag in ("sectPr","numPr","pageBreakBefore","pPrChange"):
            for child in props.findall(W+tag):
                props.remove(child)
        p.append(props)
    r = ET.SubElement(p,W+"r")
    t = ET.SubElement(r,W+"t")
    t.set(SPACE,"preserve")
    t.text = text
    return p


def add_image(parts, root, paragraph, data, width):
    from PIL import Image
    from docx.oxml.shape import CT_Inline
    require(isinstance(width,(int,float)) and 0 < width <= 500, "Invalid image width in mm")
    with Image.open(BytesIO(data)) as im:
        kind = im.format
        w,h = im.size
        im.verify()
    require(kind in ("PNG","JPEG"), "Use PNG or JPEG")
    ext = "png" if kind == "PNG" else "jpeg"
    filename = "template-" + sha256(data).hexdigest() + "." + ext
    part = "word/media/" + filename
    require(part not in parts or parts[part] == data, "Media name conflict")
    parts[part] = data
    name = "word/_rels/document.xml.rels"
    rels = xml(parts[name]) if name in parts else ET.Element(R+"Relationships", nsmap={None:R[1:-1]})
    ids = {r.get("Id") for r in rels}
    n = 1
    while "rId"+str(n) in ids:
        n += 1
    rid = "rId"+str(n)
    ET.SubElement(rels,R+"Relationship",Id=rid,Target="media/"+filename,
                  Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image")
    parts[name] = serialize(rels)
    types = xml(parts["[Content_Types].xml"])
    if not any(t.get("Extension","").lower()==ext and t.get("ContentType")=="image/"+ext for t in types):
        ET.SubElement(types,C+"Override",PartName="/"+part,ContentType="image/"+ext)
        parts["[Content_Types].xml"] = serialize(types)
    did = 1 + max((int(i) for i in root.xpath('//*[local-name()="docPr"]/@id')),default=0)
    cx = round(width*36000)
    drawing = ET.SubElement(ET.SubElement(paragraph,W+"r"),W+"drawing")
    drawing.append(CT_Inline.new_pic_inline(did,rid,filename,cx,round(cx*h/w)))


def build(baseline, plan, values_path):
    values = read_json(values_path)
    require(plan["template_sha256"] == digest(baseline), "Plan does not match template")
    parts = load_parts(baseline)
    root = xml(parts[BODY])
    paras = paragraphs(root)
    slots = plan["slots"]
    require(isinstance(values,dict) and set(values) <= set(slots), "Unknown field in values")
    audit = []
    edits = {}
    tails = {}
    occupied_rows = set()
    for key,value in values.items():
        slot = slots[key]
        index = slot["paragraph"]
        require(type(index) is int and 0 <= index < len(paras), "Unknown paragraph")
        p = paras[index]
        require(p.getparent() is not None and text_of(p)==slot["expected"],
                f"Anchor text mismatch for {key}")
        require(p.getparent().tag in (W+"body",W+"tc") and
                all(parent.tag in {W+"document", W+"body",W+"tbl",W+"tr",W+"tc"}
                    for parent in p.iterancestors()), "Protected or unsupported container")
        kind = slot["kind"]
        entry = {"field":key,"kind":kind,"paragraph":index,"texts":[],"images":[]}
        if kind in ("insert","delete_hint"):
            old = slot.get("original","")
            start = slot["offset"]
            if kind=="delete_hint":
                require(old and isinstance(value,dict) and isinstance(value.get("reason"),str)
                        and value["reason"].strip(), "Deleting a hint requires its exact text and a reason")
                entry.update(original=old,reason=value["reason"])
                new = ""
            else:
                require(not old or old.isspace(), "Insert may consume only existing blank padding")
                if old:
                    entry["consumed_padding"] = old
                require(isinstance(value,str) and value.strip(), "Expected nonempty text")
                new = value
                entry["texts"].append(new)
            edits.setdefault(index,[]).append((start,old,new))
        elif kind=="after":
            require(isinstance(value,list) and value, "Expected a list of text/image blocks")
            require(p.find(W+"pPr/"+W+"sectPr") is None, "Cannot append across a section break")
            tail = tails.get(index,p)
            for item in value:
                if isinstance(item,str):
                    require(item.strip() and not any(c in item for c in "\n\r\t"), "Use one paragraph per block")
                    newp = block(item,p)
                    entry["texts"].append(item)
                else:
                    newp = ET.Element(W+"p")
                    asset = (values_path.parent/item["image"]).resolve()
                    require(asset.is_relative_to(values_path.parent.resolve()), "Use an asset next to the values file")
                    data = asset.read_bytes()
                    tail.addnext(newp)
                    add_image(parts,root,newp,data,item["width_mm"])
                    entry["images"].append({"sha256":sha256(data).hexdigest(),"width_mm":item["width_mm"]})
                    tail = newp
                    continue
                tail.addnext(newp)
                tail = newp
            tails[index] = tail
        elif kind=="relax_text_spacing":
            # Single natural leading grows with the glyphs instead of clipping tall text.
            spacing = p.find(W+"pPr/"+W+"spacing")
            require(p.getparent().tag==W+"body" and plain(p) and text_of(p).strip()
                    and spacing is not None and spacing.get(W+"lineRule")=="exact",
                    "Expected plain body text with directly specified fixed line spacing")
            require(isinstance(value,dict) and isinstance(value.get("reason"),str)
                    and value["reason"].strip(), "Explain why this paragraph may reflow")
            multiple = value["multiple"]
            require(type(multiple) in (int,float) and 1 <= multiple <= 1.5,
                    "Expected natural line spacing between 1 and 1.5")
            entry.update(reason=value["reason"],previous_line_twips=spacing.get(W+"line"),
                         multiple=multiple)
            spacing.set(W+"line",str(round(240*multiple)))
            spacing.set(W+"lineRule","auto")
        elif kind=="compact_spacer":
            require(ordinary_spacer(p), "Expected an unfilled plain body spacer")
            require(isinstance(value,dict) and isinstance(value.get("reason"),str)
                    and value["reason"].strip(), "Explain why this space can be reduced")
            require(sum(s["paragraph"] == index for k,s in slots.items() if k in values)==1,
                    "Cannot compact a paragraph that is also a fill anchor")
            height = value["height_pt"]
            require(type(height) in (int,float) and 1 <= height <= 12, "Expected 1–12 pt")
            props = p.find(W+"pPr")
            if props is None:
                props = ET.Element(W+"pPr")
                p.insert(0,props)
            spacing = props.find(W+"spacing")
            if spacing is None:
                spacing = ET.Element(W+"spacing")
                props.insert(0,spacing)
            spacing.attrib.clear()
            for attr,v in {"before":"0","after":"0","line":str(round(20*height)),
                           "lineRule":"exact"}.items():
                spacing.set(W+attr,v)
            entry.update(reason=value["reason"],height_pt=height)
        elif kind=="allow_row_growth":
            row = next(p.iterancestors(W+"tr"),None)
            height = None if row is None else row.find(W+"trPr/"+W+"trHeight")
            require(height is not None and height.get(W+"hRule")=="exact",
                    "Expected a fixed-height table row")
            require(isinstance(value,dict) and isinstance(value.get("reason"),str)
                    and value["reason"].strip(), "Changing row height requires a reason")
            height.set(W+"hRule","atLeast")
            entry.update(reason=value["reason"], height_twips=height.get(W+"val"))
        elif kind=="rows":
            row = next(p.iterancestors(W+"tr"),None)
            require(row is not None and row not in occupied_rows,"Expected one field per example row")
            occupied_rows.add(row)
            require(all(c.tag in (W+"trPr",W+"tc",W+"tblPrEx") for c in row),
                    "Unsupported repeat structure")
            cells = row.findall(W+"tc")
            require(cells and all([c.tag for c in cell if c.tag!=W+"tcPr"]==[W+"p"] and
                        plain(cell.find(W+"p")) and not text_of(cell.find(W+"p")) and
                        cell.find(W+"tcPr/"+W+"vMerge") is None for cell in cells),
                    "Repeated rows require a blank row with one plain paragraph per cell")
            require(isinstance(value,list) and value,"Expected rows")
            tail = row
            pristine = deepcopy(row)
            for n,record in enumerate(value):
                require(isinstance(record,list) and len(record)==len(cells),"Wrong cell count")
                dest = row if n==0 else deepcopy(pristine)
                if n:
                    for node in dest.iter():
                        for attr in list(node.attrib):
                            if ET.QName(attr).localname in ("paraId","textId"):
                                del node.attrib[attr]
                    tail.addnext(dest)
                for cell,s in zip(dest.findall(W+"tc"),record):
                    require(isinstance(s,str),"Expected cell text")
                    inline_edit(cell.find(W+"p"),0,"",s)
                    if s.strip():
                        entry["texts"].append(s)
                tail = dest
        else:
            raise ValueError(f"Unknown field kind: {kind}")
        audit.append(entry)
    for index,changes in edits.items():
        p = paras[index]
        require(next(p.iterancestors(W+"tr"),None) not in occupied_rows,"Overlapping row and text fields")
        boundary = len(text_of(p))+1
        for start,old,new in sorted(changes,reverse=True):
            require(start < boundary and start+len(old)<=boundary,"Overlapping field ranges")
            inline_edit(p,start,old,new)
            boundary = start
    if values:
        parts[BODY] = serialize(root)
    return parts,audit


def compare_parts(path, expected):
    actual = load_parts(path)
    require(actual.keys()==expected.keys(),"Output package parts changed")
    for name,data in expected.items():
        require(actual[name]==data,f"Unplanned change: {name}")


def whitespace_bands(image, page_height):
    # Measure horizontal bands on the actual page. Figures, table borders and
    # other visible objects count as ink even if PDF text extraction misses them.
    from PIL import ImageOps
    mask = ImageOps.grayscale(image).point(lambda v: 255 if v < 235 else 0)
    projection = mask.getprojection()[1]
    bands = []
    start = 0
    for y,ink in enumerate([*projection,1]):
        if ink:
            height = (y-start)*page_height/image.height
            if height >= 36:
                kind = ("whole_page" if start==0 and y==image.height else "leading" if start==0
                        else "trailing" if y==image.height else "internal")
                bands.append({"position":kind,"top_pt":round(start*page_height/image.height,1),
                              "height_pt":round(height,1)})
            start = y+1
    return bands


def review(doc, audit, stage):
    import pdfplumber
    import pypdfium2 as pdfium
    pdf = render(doc,stage)
    with pdfplumber.open(pdf) as pages, pdfium.PdfDocument(pdf) as raster:
        maps = []
        streams = []
        for i,p in enumerate(pages.pages,1):
            glyphs = [(c,ch) for ch in p.chars for c in ch["text"] if not c.isspace()]
            streams.append(("".join(c for c,_ in glyphs),glyphs))
            image = raster[i-1].render(scale=1.5).to_pil()
            image.save(stage/f"page-{i}.png")
            maps.append({"page":i,"preview":f"page-{i}.png",
                         "white_bands":whitespace_bands(image,p.height),
                         "images_pt":[[im[k] for k in ("x0","top","x1","bottom")]
                                      for im in p.images]})
        for field in audit:
            findings = []
            for s in field["texts"]:
                # PDF extraction can fuse columns or drop spaces. Preserve uncertainty.
                needle = "".join(s.split())
                pattern = r"\s*".join(re.escape(c) for c in needle)
                hits = []
                for i,p in enumerate(pages.pages,1):
                    found = p.search(pattern,return_groups=False,return_chars=False)
                    # Painting order often preserves each individual cell across line breaks.
                    if not found:
                        stream,glyphs = streams[i-1]
                        for m in re.finditer(re.escape(needle),stream):
                            chars = [g for _,g in glyphs[m.start():m.end()]]
                            found.append({k:fn(g[k] for g in chars) for k,fn in
                                          (("x0",min),("top",min),("x1",max),("bottom",max))})
                    for hit in found:
                        hits.append({"page":i,"box_pt":[hit[k] for k in ("x0","top","x1","bottom")]})
                findings.append({"text":s,"matches":hits,"status":
                                 "unique_text_match" if len(hits)==1 else
                                 "ambiguous" if hits else "check_page_image"})
            field["layout"] = findings
    save_json(stage/"layout.json",{"engine":"WPS","document_sha256":digest(doc),
              "coordinate_system":"points from top left","pages":maps,"fields":audit})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    cmds = parser.add_subparsers(dest="cmd",required=True)
    imp = cmds.add_parser("import")
    imp.add_argument("source",type=Path)
    imp.add_argument("output",type=Path)
    for cmd in ["fill","verify","review"]:
        sub = cmds.add_parser(cmd)
        for arg in ["template_dir","plan","values"]:
            sub.add_argument(arg,type=Path)
        if cmd!="fill":
            sub.add_argument("document",type=Path)
        if cmd!="verify":
            sub.add_argument("output",type=Path)
    a = parser.parse_args()
    if a.cmd=="import":
        with new_output(a.output) as stage:
            import_template(a.source.resolve(),stage)
        return
    baseline = a.template_dir/"template.docx"
    parts,audit = build(baseline,read_json(a.plan),a.values)
    if a.cmd=="fill":
        with new_output(a.output) as stage:
            doc = stage/"filled.docx"
            with ZipFile(doc,"w",compression=ZIP_DEFLATED) as z:
                for name,data in parts.items():
                    z.writestr(name,data)
            compare_parts(doc,parts)
            save_json(stage/"changes.json",{"template_sha256":digest(baseline),
                      "document_sha256":digest(doc),"changes":audit})
    else:
        compare_parts(a.document,parts)
        if a.cmd=="review":
            with new_output(a.output) as stage:
                review(a.document.resolve(),audit,stage)
        else:
            print("Verified all package parts against template and declared operations.")


if __name__=="__main__":
    main()
