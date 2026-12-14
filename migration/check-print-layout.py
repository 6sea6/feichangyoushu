"""Compare the independent 14-question paper with its actual WPS and PDF output."""
import argparse
import hashlib
import json
import re
import subprocess
import zipfile
from pathlib import Path

import fitz
from lxml import etree, html


PROJECT = Path(__file__).resolve().parents[1]
FIXTURE = PROJECT / "migration/baseline/print-layout"
PROFILES = ("standard", "narrow", "manual", "manual-narrow")
FORMATS = ("docx", "pdf")
PICTURE_OWNERS = (4, 8, 11, 13, 14)
QUESTION = re.compile(r"^(\d+)\s*[.．]\s*")
W = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def generate(root):
    # The integration harness only accepts an isolated directory under qa.
    if not root.is_relative_to((PROJECT / "qa").resolve()) or root.exists():
        raise ValueError("--generate requires a new directory under the project's qa directory")
    root.mkdir(parents=True)
    workspace = root / "workspace"
    exe = PROJECT / "dev-runtime/feichang-math.exe"
    if not exe.is_file():
        raise FileNotFoundError(
            f"Missing {exe}. Run: powershell -NoProfile -ExecutionPolicy Bypass -File migration/run-dev.ps1 -Build -Check"
        )
    subprocess.run([exe, "course", "import", FIXTURE / "fixture.zip", "--data-dir", workspace,
                    "--report", root / "import.json"], check=True)
    ids = read_json(root / "import.json")["question_ids"]
    if len(ids) != 14:
        raise ValueError("Expected all 14 fixture questions to be newly imported")
    cases = []
    for profile in PROFILES:
        for fmt in FORMATS:
            manual = profile.startswith("manual")
            settings = {"space_mode": "manual", "answer_space": 6} if manual else {}
            if "narrow" in profile:
                settings["print_body_width_mm"] = 143
            case = {"name": f"{profile}-{fmt}", "workspace": str(workspace), "capture_layout": True,
                    "request": {"source": {"kind": "catalog", "question_ids": ids}, "format": fmt,
                                "settings": settings, "title": "人工留白" if manual else "图文布局验收"}}
            if manual:
                case.update(basket_question_ids=ids, basket_settings={"space_mode": "manual", "answer_space": 6})
            cases.append(case)
    write_json(root / "requests.json", cases)
    import os
    env = dict(os.environ, MATH_BANK_EXPORT_QA_ROOT=str(root))
    command = """. ./migration/gnu-workspace.ps1
Invoke-GnuWorkspace -ProjectRoot (Get-Location).Path -Action {
    Ensure-CargoLockedCache -Toolchain $env:RUSTUP_TOOLCHAIN
    $env:TAURI_CONFIG=Get-Content -Raw -Encoding utf8 crates/desktop/tauri.dev.conf.json
    & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-desktop --lib --locked --offline --features development inspect_workspace_export_requests -- --ignored
    if ($LASTEXITCODE) { throw 'Export fixture failed' }
}"""
    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command",
                    "$ErrorActionPreference='Stop'\n" + command],
                   cwd=PROJECT, env=env, check=True)
    for profile in PROFILES:
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                        PROJECT / "migration/convert-word-to-pdf.ps1",
                        "-DocumentPath", root / f"service-exports/{profile}-docx.docx",
                        "-OutputDirectory", root / "wps"], check=True)


def inspect_pdf(path):
    pages = {}
    images = []
    text_positions = {}
    current = 0
    with fitz.open(path) as pdf:
        for number, page in enumerate(pdf, 1):
            # Read PDF content order. WPS writes its page number before the body.
            for block in page.get_text("dict", flags=fitz.TEXTFLAGS_TEXT)["blocks"]:
                for line in block.get("lines", []):
                    text = "".join(span["text"] for span in line["spans"]).strip()
                    if text == str(number) and line["bbox"][1] > page.rect.height * .90:
                        continue
                    match = QUESTION.match(text)
                    if match and int(match[1]) == current + 1:
                        current += 1
                        pages[current] = [number, number]
                    if text and current:
                        pages[current][1] = number
                    for marker in ("观察下列材料", "材料结束"):
                        if marker in text:
                            if marker in text_positions:
                                raise ValueError(f"Ambiguous material anchor {marker} in {path}")
                            text_positions[marker] = (number, line["bbox"][1], line["bbox"][3])
            for image in page.get_image_info():
                rect = fitz.Rect(image["bbox"])
                if not page.rect.contains(rect):
                    raise ValueError(f"Figure outside page {number} in {path}")
                images.append((number, rect))
        count = len(pdf)
    if len(pages) != 14 or len(images) != len(PICTURE_OWNERS):
        raise ValueError(f"Unexpected question or raster figure count in {path}: {len(pages)}, {len(images)}")
    for owner, (number, _) in zip(PICTURE_OWNERS, images):
        pages[owner][1] = max(pages[owner][1], number)
    number, rect = images[-1]
    before, after = text_positions["观察下列材料"], text_positions["材料结束"]
    anchored = (before[0], before[2]) <= (number, rect.y0) and (number, rect.y1) <= (after[0], after[1])
    return dict(pages=count, body_pages=[pages[i] for i in range(1, 15)], picture_pages=[n for n, _ in images],
                split_questions=[q for q, (first, last) in pages.items() if first != last],
                fixed_width_mm=round(images[3][1].width * 25.4 / 72, 2), material_anchor=anchored)


def manual_budgets(file, diag):
    if file.suffix == ".docx":
        with zipfile.ZipFile(file) as archive:
            body = etree.fromstring(archive.read("word/document.xml")).find("w:body", W)
        counts = {}
        owner = None
        for block in body:
            text = "".join(block.xpath(".//w:t/text()", namespaces=W))
            match = QUESTION.match(text)
            if match:
                owner = int(match[1])
            if owner in (13, 14) and block.tag == "{%s}p" % W["w"] and not text.strip():
                spacing = block.find("w:pPr/w:spacing", W)
                if spacing is not None and spacing.get("{%s}lineRule" % W["w"]) == "exact" and text:
                    counts[owner] = counts.get(owner, 0) + 1
        return [counts.get(i, 0) for i in (13, 14)]
    tree = html.fromstring((diag / "print.html").read_bytes())
    counts = {}
    for section in tree.xpath("//section"):
        match = QUESTION.match(section.text_content().strip())
        if match:
            counts[int(match[1])] = len(section.xpath('.//div[@class="answer-line"]'))
    return [counts[i] for i in (13, 14)]


def measure(root, report, profile, fmt):
    name = f"{profile}-{fmt}"
    file = root / "service-exports" / report["filename"]
    diag = root / "diagnostics" / name
    word = fmt == "docx"
    pdf = root / "wps" / f"{name}.pdf" if word else file
    if word:
        evidence = read_json(pdf.with_suffix(".render.json"))
        digest = hashlib.sha256(file.read_bytes()).hexdigest().upper()
        if (evidence.get("actual_engine") != "WPS Office" or evidence["status"] != "success"
                or digest != evidence["source_sha256_before"] or digest != evidence["source_sha256_after"]):
            raise ValueError(f"WPS evidence does not match {file}")
    fit = report["page_fit"]
    engine = fit["layout_engine"]
    audit = next(row for row in fit["layout_audit"]["profiles"]
                 if row["profile"] == ("wps-font-budget" if word else "pdf-css-budget"))
    predicted = dict(pages=audit["estimated_pages"], picture_pages=audit["picture_pages"],
                     body_pages=[q[:2] for q in audit["question_pages"]],
                     split_questions=[i for i, q in enumerate(audit["question_pages"], 1) if q[0] != q[1]])
    actual = inspect_pdf(pdf)
    if profile.startswith("manual"):
        actual["working_lines"] = manual_budgets(file, diag)
    if len(predicted["picture_pages"]) != len(actual["picture_pages"]):
        raise ValueError(f"Predicted image count differs for {name}")
    if len(predicted["body_pages"]) != len(actual["body_pages"]):
        raise ValueError(f"Predicted question count differs for {name}")
    mismatches = [i for i, (p, a) in enumerate(zip(predicted["body_pages"], actual["body_pages"]), 1) if p != a]
    errors = dict(body_pages=len(mismatches), pages=abs(predicted["pages"] - actual["pages"]),
                  picture_pages=sum(a != p for a, p in zip(actual["picture_pages"], predicted["picture_pages"])),
                  split_questions=len(set(predicted["split_questions"]) ^ set(actual["split_questions"])))
    return dict(revision=engine["revision"], predicted=predicted, actual=actual, errors=errors,
                body_page_mismatches=mismatches,
                cache_hit=engine["cache_hit"], planning_ms=engine.get("planning_ms", engine["layout_ms"]),
                layout_ms=engine["layout_ms"], audit_ms=engine.get("audit_ms"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--generate", action="store_true", help="import, export and render a fresh suite")
    parser.add_argument("--baseline", type=Path, default=FIXTURE / "baseline.json")
    args = parser.parse_args()
    root = args.root.resolve()
    if args.generate:
        generate(root)
    reports = {r["filename"]: r for r in read_json(root / "service-exports/report.json")["exports"]}
    baseline = read_json(args.baseline)
    samples = {}
    failures = []
    for profile in PROFILES:
        for fmt in FORMATS:
            name = f"{profile}-{fmt}"
            row = measure(root, reports[f"{name}.{fmt}"], profile, fmt)
            samples[name] = row
            actual = row["actual"]
            prior = baseline[name]
            row["planning_delta_ms"] = row["planning_ms"] - prior["planning_ms"] if row["cache_hit"] == prior["cache_hit"] else None
            if actual["pages"] != prior["actual"]["pages"] or actual["picture_pages"] != prior["actual"]["picture_pages"]:
                failures.append(f"{name}: actual pagination changed")
            if actual["split_questions"] != prior["actual"]["split_questions"]:
                failures.append(f"{name}: actual body splits changed")
            if "body_pages" in prior["actual"] and actual["body_pages"] != prior["actual"]["body_pages"]:
                failures.append(f"{name}: actual question start/end pages changed")
            if any(row["errors"][k] > v for k, v in prior["errors"].items()):
                failures.append(f"{name}: prediction error increased (body page mismatches: {row['body_page_mismatches']})")
            if (not actual["material_anchor"] or abs(actual["fixed_width_mm"] - 49) > .3
                    or ("working_lines" in actual and actual["working_lines"] != [6, 6])):
                failures.append(f"{name}: material anchor, fixed width or manual budget changed")
    write_json(root / "comparison.json", samples)
    print(f"{len(samples)} cases, {len(failures)} differences; {root / 'comparison.json'}")
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
