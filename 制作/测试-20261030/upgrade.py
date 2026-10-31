from pathlib import Path
p=Path('制作/测试-20261030/make_content.py');s=p.read_text(encoding='utf-8');s=s.replace('import fitz,json,re,sys,copy,xml.etree.ElementTree as ET','import fitz,json,re,sys,copy,io,unicodedata,xml.etree.ElementTree as ET\nfrom fontTools.ttLib import TTFont\nfrom svglib.svglib import svg2rlg')
s=s.replace("roots.append(flatten(ET.fromstring(p.get_svg_image())))",'''rr=flatten(ET.fromstring(p.get_svg_image()))
  # Recover invalid Unicode from the embedded font's own cmap, by SVG font ID.
  maps={}
  for fx in p.get_fonts():
   try:
    ff=TTFont(io.BytesIO(d.extract_font(fx[0])[3]),fontNumber=0)
    maps[fx[4]]={ff.getGlyphID(v):unicodedata.normalize('NFKC',chr(c)) for c,v in ff.getBestCmap().items()}
   except Exception:pass
  for e in rr:
   if e.tag==NS+'use' and '\\ufffd' in e.get('data-text',''):
    ref=e.get(XL+'href','');mm=re.search(r'font_(\\d+)_(\\d+)',ref)
    if mm:
     # MuPDF font IDs follow resource enumeration rather than xref IDs.
     gid=int(mm[2]);choices={v[gid] for v in maps.values() if gid in v}
     if len(choices)==1:e.set('data-text',next(iter(choices)))
  roots.append(rr)''')
s=s.replace("if tag!='use':continue",'''if tag=='path':
     solo=ET.Element(root.tag,root.attrib);solo.append(copy.deepcopy(e))
     dr=svg2rlg(io.BytesIO(ET.tostring(solo)));bb=dr.getBounds() if dr else None
     if bb:
      xx0,yy0,xx1,yy1=bb; h=float(root.get('height'));yy0,yy1=h-yy1,h-yy0
      if xmin<=xx0 and xx1<=xmax and lo<=yy0 and yy1<hi:panel.append(copy.deepcopy(e))
     continue
    if tag!='use':continue''')
p.write_text(s,encoding='utf-8')
