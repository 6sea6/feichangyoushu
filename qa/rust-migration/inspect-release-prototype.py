import argparse
import hashlib
import json
from pathlib import Path

import pdfplumber
from pypdf import PdfReader
from pypdf.generic import IndirectObject, StreamObject


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(65536):
            digest.update(chunk)
    return digest.hexdigest()


def inspect(pdf_directory, executable):
    pdf = pdf_directory / "prototype.pdf"
    producer = json.loads((pdf_directory / "prototype-result.json").read_text("utf-8"))
    postprocess = json.loads((pdf_directory / "postprocessing.json").read_text("utf-8"))
    reader = PdfReader(pdf, strict=True)
    images = {}
    descriptors = set()
    font_names = set()
    for generation, entries in reader.xref.items():
        for object_id in entries:
            if object_id == 0:
                continue
            value = reader.get_object(IndirectObject(object_id, generation, reader))
            if not isinstance(value, dict):
                continue
            if value.get("/FontName"):
                descriptors.add(str(value["/FontName"]))
            if value.get("/BaseFont"):
                font_names.add(str(value["/BaseFont"]))
            if isinstance(value, StreamObject) and value.get("/Subtype") == "/Image":
                images[f"{object_id} {generation}"] = hashlib.sha256(value._data).hexdigest()
    if images != postprocess["preserved_image_stream_sha256"]:
        raise ValueError("Published image streams differ from the postprocessor verification report")
    pages = []
    with pdfplumber.open(pdf) as document:
        for number, page in enumerate(document.pages, start=1):
            footer = [
                character
                for character in page.chars
                if character["text"] == str(number) and character["top"] > page.height - 45
            ]
            if len(footer) != 1:
                raise ValueError("Expected exactly one footer character in this two-page fixture")
            character = footer[0]
            center_error = (character["x0"] + character["x1"] - page.width) / 2
            if abs(character["size"] - 9) > 0.001 or abs(center_error) > 0.01:
                raise ValueError("Footer is not centered 9pt")
            pages.append(
                {
                    "page": number,
                    "width_pt": page.width,
                    "height_pt": page.height,
                    "rotation": page.rotation,
                    "footer": {
                        "text": character["text"],
                        "font": character["fontname"],
                        "size_pt": character["size"],
                        "center_delta_pt": center_error,
                        "bbox_top_origin_pt": [
                            character["x0"], character["top"], character["x1"], character["bottom"]
                        ],
                    },
                }
            )
    binary = executable.read_bytes()
    pe_offset = int.from_bytes(binary[60:64], "little")
    if binary[:2] != b"MZ" or binary[pe_offset:pe_offset + 4] != b"PE\0\0":
        raise ValueError("Not a PE executable")
    subsystem_offset = pe_offset + 24 + 68
    subsystem = int.from_bytes(binary[subsystem_offset:subsystem_offset + 2], "little")
    candidates = [executable, executable.parent / "WebView2Loader.dll"]
    candidates.extend(sorted((executable.parent / "resources").rglob("*")))
    files = [
        {
            "path": str(path.relative_to(executable.parent)),
            "bytes": path.stat().st_size,
            "sha256": sha256(path),
        }
        for path in candidates
        if path.is_file()
    ]
    if producer["pdfium_validation"]["sha256"] != sha256(pdf):
        raise ValueError("Published PDF does not match PDFium validation")
    return {
        "format": "math-bank-release-prototype-inspection",
        "version": 1,
        "scope": "Synthetic two-page prototype only; read-only pypdf/pdfplumber/PE inspection",
        "source_revision": producer["source_revision"],
        "pdf": {
            "path": str(pdf),
            "bytes": pdf.stat().st_size,
            "sha256": sha256(pdf),
            "pages": pages,
            "page_count": len(reader.pages),
            "font_descriptor_names": sorted(descriptors),
            "other_base_font_names": sorted(font_names),
            "postprocessed_image_streams_match": True,
            "encoded_image_stream_sha256": images,
            "normalized_exact_skia_srgb_images": postprocess["normalized_skia_images"],
            "visual_review": "not_assessed_by_this_script",
        },
        "executable": {
            "path": str(executable),
            "bytes": len(binary),
            "sha256": sha256(executable),
            "pe_subsystem": subsystem,
            "windows_gui_subsystem": subsystem == 2,
        },
        "prototype_candidate_files": files,
        "prototype_candidate_bytes": sum(entry["bytes"] for entry in files),
        "footprint_scope": "Existing candidate EXE/loader/resources only; not installed application size or NSIS size. Shared Runtime, standalone installer, user data and cache excluded.",
        "unverified": [
            "Full question semantics and business export entrances",
            "Microsoft Word and clean Windows font selection",
            "Offline NSIS installation and minimum Runtime version",
            "Startup, total idle memory, repeated export peak and cleanup performance",
        ],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("pdf_directory", type=Path)
    parser.add_argument("executable", type=Path)
    parser.add_argument("report", type=Path)
    arguments = parser.parse_args()
    if not all(path.is_absolute() for path in vars(arguments).values()):
        parser.error("All paths must be absolute")
    result = inspect(arguments.pdf_directory, arguments.executable)
    with arguments.report.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(result, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    print(json.dumps({"pages": result["pdf"]["page_count"], "image_streams": len(result["pdf"]["encoded_image_stream_sha256"]), "gui_subsystem": result["executable"]["windows_gui_subsystem"], "candidate_bytes": result["prototype_candidate_bytes"]}))


if __name__ == "__main__":
    main()
