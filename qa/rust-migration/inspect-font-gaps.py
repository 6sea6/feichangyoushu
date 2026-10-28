import collections
import hashlib
import json
from pathlib import Path
import struct
import sys
import xml.etree.ElementTree as ET
import zipfile

import pdfplumber
from pypdf import PdfReader


ROOT = Path(__file__).resolve().parents[2]
QA = Path(__file__).resolve().parent / "prototype-20261024"
NS = {
    "w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
    "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
}


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def sfnt_info(data):
    if data[:4] not in (b"OTTO", b"\0\1\0\0", b"true"):
        return {"format": data[:4].hex(), "sfnt": False}
    count = struct.unpack_from(">H", data, 4)[0]
    tables = {}
    for index in range(count):
        tag, checksum, offset, length = struct.unpack_from(">4sIII", data, 12 + 16 * index)
        tables[tag.decode("ascii")] = data[offset:offset + length]
    names = collections.defaultdict(set)
    name = tables.get("name", b"")
    if name:
        name_count, strings_offset = struct.unpack_from(">HH", name, 2)
        for index in range(name_count):
            platform, encoding, language, name_id, length, offset = struct.unpack_from(
                ">HHHHHH", name, 6 + 12 * index
            )
            if name_id not in (1, 2, 4, 5, 6, 16, 17):
                continue
            value = name[strings_offset + offset:strings_offset + offset + length]
            codec = "utf-16-be" if platform in (0, 3) else "mac_roman"
            names[str(name_id)].add(value.decode(codec, errors="replace"))
    os2 = tables.get("OS/2", b"")
    cmap = tables.get("cmap", b"")
    codepoint = 0x1D62
    cmap_checks = []
    if cmap:
        subtable_count = struct.unpack_from(">H", cmap, 2)[0]
        for index in range(subtable_count):
            platform, encoding, offset = struct.unpack_from(">HHI", cmap, 4 + 8 * index)
            if platform != 0 and (platform, encoding) not in ((3, 1), (3, 10)):
                continue
            format_id = struct.unpack_from(">H", cmap, offset)[0]
            glyph = None
            if format_id == 4:
                segment_count = struct.unpack_from(">H", cmap, offset + 6)[0] // 2
                for segment in range(segment_count):
                    end_code = struct.unpack_from(">H", cmap, offset + 14 + segment * 2)[0]
                    start_code = struct.unpack_from(">H", cmap, offset + 16 + segment_count * 2 + segment * 2)[0]
                    if start_code <= codepoint <= end_code:
                        delta = struct.unpack_from(">h", cmap, offset + 16 + segment_count * 4 + segment * 2)[0]
                        range_address = offset + 16 + segment_count * 6 + segment * 2
                        range_offset = struct.unpack_from(">H", cmap, range_address)[0]
                        if range_offset:
                            glyph_address = range_address + range_offset + (codepoint - start_code) * 2
                            glyph = struct.unpack_from(">H", cmap, glyph_address)[0]
                            glyph = (glyph + delta) & 0xFFFF if glyph else 0
                        else:
                            glyph = (codepoint + delta) & 0xFFFF
                        break
                glyph = glyph or 0
            elif format_id == 12:
                group_count = struct.unpack_from(">I", cmap, offset + 12)[0]
                for group in range(group_count):
                    start, end, first_glyph = struct.unpack_from(">III", cmap, offset + 16 + group * 12)
                    if start <= codepoint <= end:
                        glyph = first_glyph + codepoint - start
                        break
                glyph = glyph or 0
            if glyph is not None:
                cmap_checks.append({"platform": platform, "encoding": encoding, "format": format_id, "glyph_id": glyph})
    result = {
        "sfnt": True,
        "format": "CFF OpenType" if "CFF " in tables else "TrueType outlines",
        "tables": sorted(tables),
        "table_sha256": {tag: sha256(value) for tag, value in sorted(tables.items())},
        "names": {key: sorted(value) for key, value in sorted(names.items())},
        "u1d62_cmap": cmap_checks,
        "u1d62_covered": any(item["glyph_id"] for item in cmap_checks),
    }
    if len(os2) >= 10:
        result["os2_weight_class"] = struct.unpack_from(">H", os2, 4)[0]
        result["os2_fs_type"] = struct.unpack_from(">H", os2, 8)[0]
    return result


def inspect_docx(path):
    with zipfile.ZipFile(path) as archive:
        font_table = ET.fromstring(archive.read("word/fontTable.xml"))
        settings = ET.fromstring(archive.read("word/settings.xml"))
        document = ET.fromstring(archive.read("word/document.xml"))
        result = {
            "path": str(path.relative_to(ROOT)),
            "sha256": sha256(path.read_bytes()),
            "font_table_xml": ET.tostring(font_table, encoding="unicode"),
            "math_fonts": [node.attrib for node in settings.findall(".//m:mathFont", NS)],
            "math_run_requested_fonts": dict(collections.Counter(
                tuple(sorted(node.attrib.items()))
                for node in document.findall(".//m:r/w:rPr/w:rFonts", NS)
            )),
            "settings_embedding": {node.tag.split("}")[-1]: node.attrib for node in settings if "embed" in node.tag.lower() or "subset" in node.tag.lower()},
            "embedded_fonts": [],
        }
        result["math_run_requested_fonts"] = [
            {"attributes": dict(attributes), "count": count}
            for attributes, count in result["math_run_requested_fonts"].items()
        ]
        relation_path = "word/_rels/fontTable.xml.rels"
        if relation_path in archive.namelist():
            relations = {node.attrib["Id"]: node.attrib["Target"] for node in ET.fromstring(archive.read(relation_path))}
            for font in font_table.findall("w:font", NS):
                for embedding in font:
                    if "embed" not in embedding.tag.lower():
                        continue
                    target = relations[embedding.attrib["{" + NS["r"] + "}id"]]
                    data = bytearray(archive.read("word/" + target.lstrip("/")))
                    key = embedding.attrib.get("{" + NS["w"] + "}fontKey", "")
                    if key:
                        key_bytes = bytes.fromhex(key.strip("{}").replace("-", ""))[::-1]
                        for index in range(min(32, len(data))):
                            data[index] ^= key_bytes[index % 16]
                    result["embedded_fonts"].append({
                        "family": font.attrib.get("{" + NS["w"] + "}name"),
                        "role": embedding.tag.split("}")[-1],
                        "part": target,
                        "decoded_sha256": sha256(data),
                        "font": sfnt_info(data),
                    })
        return result


def inspect_pdf(path):
    reader = PdfReader(path)
    seen = set()
    fonts = []
    for page in reader.pages:
        for name, indirect in page["/Resources"]["/Font"].items():
            if indirect.idnum in seen:
                continue
            seen.add(indirect.idnum)
            font = indirect.get_object()
            descendent = font.get("/DescendantFonts", [font])[0].get_object()
            descriptor = descendent.get("/FontDescriptor", {}).get_object()
            record = {"xref": indirect.idnum, "resource_name": name, "base_font": str(font.get("/BaseFont")), "descriptor_font_name": str(descriptor.get("/FontName")), "font_streams": []}
            for key in ("/FontFile", "/FontFile2", "/FontFile3"):
                if key in descriptor:
                    stream = descriptor[key].get_object()
                    data = stream.get_data()
                    record["font_streams"].append({"kind": key, "subtype": str(stream.get("/Subtype")), "bytes": len(data), "sha256": sha256(data), "font": sfnt_info(data)})
            fonts.append(record)
    text_by_font = collections.defaultdict(list)
    with pdfplumber.open(path) as pdf:
        for page_index, page in enumerate(pdf.pages, 1):
            for char in page.chars:
                text_by_font[char["fontname"]].append({"page": page_index, "text": char["text"], "size": char["size"]})
    return {"path": str(path.relative_to(ROOT)), "sha256": sha256(path.read_bytes()), "fonts": fonts, "text_by_font": {name: {"characters": len(chars), "text": "".join(char["text"] for char in chars), "pages": sorted({char["page"] for char in chars}), "sizes": sorted({round(char["size"], 5) for char in chars})} for name, chars in text_by_font.items()}}


def main():
    output = Path(sys.argv[1])
    if not output.is_absolute() or output.exists():
        raise ValueError("Require a new absolute JSON output path")
    source_docx = QA / "字体内嵌 DOCX" / "prototype.docx"
    edited_docx = source_docx.parent / "WPS实际验收" / "editable-equation-proof.docx"
    source_pdf = source_docx.parent / "WPS实际验收" / "native-render.pdf"
    asset_paths = [ROOT / "crates/desktop/resources/fonts" / path for path in ["noto-serif-sc/NotoSerifSC-Regular.otf", "liberation-serif/LiberationSerif-Regular.ttf", "stix-two-math/STIXTwoMath-Regular.otf"]]
    input_paths = [source_docx, edited_docx, source_pdf] + asset_paths
    before = {str(path.relative_to(ROOT)): sha256(path.read_bytes()) for path in input_paths}
    result = {
        "format": "math-bank-font-gap-inspection",
        "version": 1,
        "scope": "Read-only existing DOCX/PDF and fixed font binary inspection; no native software session, font installation, font conversion, new document or formal data access",
        "font_table_parser": "Small SFNT name, OS/2 and Unicode cmap format 4/12 inspector; not a font rasterizer or full OpenType validator",
        "assets": [{"path": str(path.relative_to(ROOT)), "sha256": before[str(path.relative_to(ROOT))], "font": sfnt_info(path.read_bytes())} for path in asset_paths],
        "source_docx": inspect_docx(source_docx),
        "wps_saved_copy": inspect_docx(edited_docx),
        "wps_pdf": inspect_pdf(source_pdf),
        "input_hashes_before": before,
    }
    reference_tables = {asset["path"]: asset["font"].get("table_sha256", {}) for asset in result["assets"]}
    for font in result["wps_pdf"]["fonts"]:
        for stream in font["font_streams"]:
            stream_tables = stream["font"].get("table_sha256", {})
            stream["same_tables_against_fixed_asset"] = {
                asset: [tag for tag, digest in tables.items() if stream_tables.get(tag) == digest]
                for asset, tables in reference_tables.items()
            }
    after = {str(path.relative_to(ROOT)): sha256(path.read_bytes()) for path in input_paths}
    if before != after:
        raise ValueError("Input bytes changed")
    result["input_hashes_after"] = after
    result["all_inputs_unchanged"] = True
    output.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"output": str(output), "inputs": len(input_paths), "all_inputs_unchanged": True, "pdf_font_names": [font["base_font"] for font in result["wps_pdf"]["fonts"]]}, ensure_ascii=False))


if __name__ == "__main__":
    main()
