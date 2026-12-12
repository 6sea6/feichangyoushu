"""Convert one untrusted candidate to a validated, outlined SVG and its Edge raster."""

from __future__ import annotations

import base64
from decimal import Decimal, InvalidOperation
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
from xml.etree import ElementTree as ET

from PIL import Image, ImageChops, ImageDraw, ImageStat

PROJECT = Path(__file__).resolve().parents[2]
SCRATCH = Path("F:/LAB/AGENT/antigravity/scratch")
T95 = SCRATCH / "t95_png2svg_pilot/tmp"


def _override(name):
    value = os.environ.get("PNG2SVG_" + name, "").strip()
    return Path(value).expanduser().resolve() if value else None


def _tool(name, executable, fallback):
    return _override(name) or Path(shutil.which(executable) or fallback).resolve()


def _tex_bin():
    if directory := _override("TEX_BIN"):
        return directory
    if exe := shutil.which("xelatex.exe"):
        directory = Path(exe).resolve().parent
        if (directory / "dvisvgm.exe").is_file():
            return directory
    return Path("C:/Users/MSI-NB/AppData/Local/CodexTikZ/TinyTeX/bin/windows")


PILOT = _override("PILOT") or SCRATCH / "t96_auto_loop_pilot"
TEX_BIN = _tex_bin()
EDGE = _tool("EDGE", "msedge.exe", "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe")
OPTIMIZER = _tool("OPTIMIZER", "optimize-svg.mjs", PROJECT / "migration/svg-optimize/optimize-svg.mjs")
MUTOOL = _tool("MUTOOL", "mutool.exe", T95 / "mupdf-1.28.5-windows/mutool.exe")
TEXMFHOME = _override("TEXMFHOME") or T95 / "texmf"
SVG = "{http://www.w3.org/2000/svg}"
XLINK = "{http://www.w3.org/1999/xlink}"
ET.register_namespace("", SVG[1:-1])
ET.register_namespace("xlink", XLINK[1:-1])
DRAWABLE = set("path line polyline polygon rect circle ellipse".split())
ELEMENTS = DRAWABLE | set(
    "svg g defs use symbol clipPath mask pattern linearGradient radialGradient stop marker".split()
)
LOCAL_URL = re.compile(r"""url\(\s*(['"]?)(#[\w.:-]+)\1\s*\)""", re.I)
FRAGMENT = re.compile(r"#[\w.:-]+")
TEX_PROLOG = re.compile(r"\\documentclass\s*(?:\[[^\]]*\]\s*)?\{standalone\}")
TEX_FENCES = re.compile(r"(?ms)^ *\x60{3}(?:latex|tex)[ \t]*\r?\n(.*?)^ *\x60{3}[ \t]*$")
TEX_FORBIDDEN = re.compile(
    r"\\(?:input|include|includegraphics|includepdf|openin|openout|read|write|special|"
    r"immediate|catcode|endlinechar|scantokens|csname|directlua|latelua|pdfobj|pdfxform|"
    r"@@input|ShellEscape|VerbatimInput|lstinputlisting|InputIfFileExists|"
    r"addfontfeature|newfontfamily)\b"
    r"|\^\^|\.\.[\\/]",
    re.I,
)
PDF_FONT_RE = re.compile(r'"(?:[A-Z]{6}\+)?([^"]+)"')
CM_FALLBACK_RE = re.compile(r"^(?:CM(?:R|MI|SY|EX|BX|TI|TT|SS)|LMRoman|LMMath)", re.I)


class CandidateError(ValueError):
    pass


def configure_runtime(runtime):
    runtime.mkdir(parents=True, exist_ok=True)
    for name in ("TEMP", "TMP", "TMPDIR", "TEXMFVAR", "TEXMFCACHE", "TEXMFCONFIG", "TEXMFOUTPUT"):
        folder = runtime / ("temp" if name in {"TEMP", "TMP", "TMPDIR"} else name)
        folder.mkdir(exist_ok=True)
        os.environ[name] = str(folder)
    # Without the pilot tree, leave the user's TeX distribution defaults intact.
    if TEXMFHOME.is_dir() or _override("TEXMFHOME"):
        os.environ["TEXMFHOME"] = str(TEXMFHOME)
    os.environ.update(openin_any="p", openout_any="p",
                      MKTEXPK="0", MKTEXTFM="0", PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1")
    os.environ["PATH"] = str(MUTOOL.parent) + os.pathsep + os.environ["PATH"]


def extract_tex(reply):
    fenced = TEX_FENCES.findall(reply)
    source = fenced[0] if len(fenced) == 1 else reply
    start = TEX_PROLOG.search(source)
    end = source.find(r"\end{document}", start.end() if start else 0)
    if not start or end == -1 or len(fenced) > 1:
        raise CandidateError("Expected one complete standalone document through \\end{document}")
    tex = source[start.start():end + len(r"\end{document}")] + "\n"
    uncommented = re.sub(r"(?<!\\)%[^\n]*", "", tex)
    if uncommented.count(r"\documentclass") != 1 or r"\begin{document}" not in uncommented:
        raise CandidateError("Expected exactly one standalone document")
    found = TEX_FORBIDDEN.search(uncommented)
    if found:
        raise CandidateError(f"Unsupported external I/O or low-level TeX primitive: {found[0]}")
    return tex


def svg_root(data):
    if re.search(rb"<[!?](?!-{2})", data):
        raise CandidateError("SVG contains an XML declaration, processing instruction or DTD")
    try:
        root = ET.fromstring(data)
    except ET.ParseError as exc:
        raise CandidateError(f"Malformed SVG: {exc}") from exc
    if root.tag != SVG + "svg":
        raise CandidateError("Missing SVG namespace/root")
    try:
        values = tuple(Decimal(v) for v in re.split(r"[\s,]+", root.get("viewBox", "").strip()))
    except InvalidOperation as exc:
        raise CandidateError("Malformed SVG viewBox") from exc
    if (len(values) != 4 or not all(v.is_finite() and abs(v) <= 10_000_000 for v in values)
        or min(values[2:]) <= 0):
        raise CandidateError(f"Invalid SVG viewBox: {root.get('viewBox')}")
    return root, values


def decimal_text(value):
    return format(value.normalize(), "f")


def normalize_svg(data):
    root, values = svg_root(data)
    root.set("width", decimal_text(values[2]) + "pt")
    root.set("height", decimal_text(values[3]) + "pt")
    return ET.tostring(root, encoding="utf-8")


def validate_svg(data):
    root, values = svg_root(data)
    ids, references = set(), set()
    for node in root.iter():
        if not node.tag.startswith(SVG) or node.tag[len(SVG):] not in ELEMENTS:
            raise CandidateError(f"Forbidden SVG element: {node.tag}")
        if (node.text or "").strip() or (node.tail or "").strip():
            raise CandidateError(f"Unexpected SVG text in {node.tag}")
        if node_id := node.get("id"):
            if node_id in ids:
                raise CandidateError(f"Duplicate SVG ID: {node_id}")
            ids.add(node_id)
        href = None
        for attr, value in node.attrib.items():
            local = attr.rsplit("}", 1)[-1].lower()
            # dvisvgm uses this declaration for tiles with strokes crossing
            # their symbol bounds. Allow only this literal CSS declaration.
            safe_overflow = node.tag == SVG + "symbol" and re.fullmatch(r"overflow\s*:\s*visible\s*;?", value)
            if (local.startswith("on") or (local == "style" and not safe_overflow)
                or (attr.startswith("{") and attr != XLINK + "href")):
                raise CandidateError(f"Forbidden SVG attribute: {attr}")
            if local == "href":
                if href or not FRAGMENT.fullmatch(value):
                    raise CandidateError(f"Invalid or external SVG href: {value}")
                href = value
                references.add(value[1:])
            matches = list(LOCAL_URL.finditer(value))
            if re.search(r"url\s*\(|\\|@import", LOCAL_URL.sub("", value), re.I):
                raise CandidateError(f"Invalid or external SVG URL in {attr}")
            references.update(match[2][1:] for match in matches)
        if node.tag == SVG + "use" and not href:
            raise CandidateError("SVG use has no local href")
    if references - ids:
        raise CandidateError(f"Dangling SVG references: {', '.join(sorted(references - ids))}")
    if not any(node.tag[len(SVG):] in DRAWABLE for node in root.iter()):
        raise CandidateError("SVG has no vector geometry")
    for key, value in zip(("width", "height"), values[2:]):
        if root.get(key) != decimal_text(value) + "pt":
            raise CandidateError(f"SVG root {key} does not match viewBox in pt")
    return values


def run_process(args, folder, name, data=None, timeout=90, edge=False):
    started = time.monotonic()
    try:
        result = subprocess.run(args, cwd=folder, input=data, capture_output=True, timeout=timeout,
                                creationflags=subprocess.CREATE_NO_WINDOW if edge else 0)
    except subprocess.TimeoutExpired as exc:
        raise CandidateError(f"{name} exceeded {timeout} seconds") from exc
    (folder / f"{name}.stdout").write_bytes(result.stdout)
    (folder / f"{name}.stderr").write_bytes(result.stderr)
    return result, round(time.monotonic() - started, 2)


def diagnostics(result, contextual=False):
    lines = (result.stdout + b"\n" + result.stderr).decode("utf-8", "replace").strip().splitlines()
    if contextual:
        nearby = next((i for i, line in enumerate(lines) if re.search(r"\.tex:\d+:|^!", line)), None)
        if nearby is not None:
            lines = lines[max(0, nearby - 2):nearby + 12]
    return "\n".join(lines[-30:])[-5000:]


def fit_size(size, limit=1350):
    return tuple(max(1, round(float(x / max(size)) * limit)) for x in size)


def edge_screenshot(html, screenshot, profile, width, height):
    screenshot.unlink(missing_ok=True)
    result, _ = run_process(
        [EDGE, "--headless=new", "--disable-gpu", "--disable-background-networking",
         "--disable-crash-reporter", "--disable-breakpad", "--disable-extensions", "--no-first-run",
         "--no-default-browser-check", "--force-device-scale-factor=1", "--hide-scrollbars",
         f"--user-data-dir={profile}", f"--window-size={width},{height}",
         f"--screenshot={screenshot}", html.as_uri()],
        screenshot.parent, screenshot.stem + ".edge", timeout=50, edge=True,
    )
    if result.returncode or not screenshot.is_file():
        raise CandidateError(f"Edge screenshot failed: {diagnostics(result)}")


def render(svg, folder, runtime, name):
    values = validate_svg(svg)
    width, height = fit_size(values[2:])
    html, screenshot = folder / f"{name}.render.html", folder / f"{name}.render.png"
    uri = base64.b64encode(svg).decode("ascii")
    html.write_text(
        '<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" '
        'content="default-src \'none\'; img-src data:; style-src \'unsafe-inline\'">'
        f'<img style="position:absolute;left:0;top:0" width="{width}" height="{height}" '
        f'src="data:image/svg+xml;base64,{uri}">', encoding="utf-8",
    )
    edge_screenshot(html, screenshot, runtime / "edge-profile", max(width + 40, 600), max(height + 180, 600))
    with Image.open(screenshot) as image:
        if image.width < width or image.height < height:
            raise CandidateError(f"Edge bitmap {image.size} smaller than SVG viewport {width}x{height}")
        raster = image.crop((0, 0, width, height)).convert("RGB")
    if raster.convert("L").getextrema()[0] > 245:
        raise CandidateError("SVG renders blank")
    html.unlink()
    screenshot.unlink()
    return values, raster


def compare_png(qid, number, png, folder, rendered=None):
    with Image.open(png) as image:
        rgba = image.convert("RGBA")
    source = Image.new("RGB", rgba.size, "white")
    source.paste(rgba, mask=rgba.getchannel("A"))
    source = source.resize(fit_size(source.size), Image.Resampling.LANCZOS)
    width = max(source.width, rendered.width if rendered else 800) + 48
    height = max(source.height, rendered.height if rendered else 400) + 64
    canvas = Image.new("RGB", (width * 2 + 3, height), "white")
    draw = ImageDraw.Draw(canvas)
    draw.rectangle((0, 0, canvas.width, 37), fill="#eef1f4")
    draw.rectangle((width, 0, width + 2, height), fill="#bbc2ca")
    for left, label, picture in (
        (0, f"Q{qid} / Source PNG", source),
        (width + 3, f"Q{qid} / Round {number} / Vector SVG", rendered),
    ):
        draw.text((left + 20, 8), label, fill="#23292f", font_size=19)
        if picture is None:
            draw.text((left + 20, 72), "No validated SVG. See round log.", fill="#98252a", font_size=19)
        else:
            canvas.paste(picture, (left + (width - picture.width) // 2, 48 + (height - 60 - picture.height) // 2))
    canvas.save(folder / "compare.png")


def compile_round(qid, number, png, reply, folder, runtime):
    meta = {"compile_ok": False, "svg_ok": False}
    raster = None
    try:
        (folder / "figure.tex").write_text(extract_tex(reply), encoding="utf-8")
        process, meta["tex_seconds"] = run_process(
            [TEX_BIN / "xelatex.exe", "-no-shell-escape", "-interaction=nonstopmode",
             "-file-line-error", "-halt-on-error", "-output-directory=.", "figure.tex"], folder, "xelatex",
        )
        if process.returncode:
            raise CandidateError("XeLaTeX:\n" + diagnostics(process, contextual=True))
        process, _ = run_process([MUTOOL, "info", "-F", "figure.pdf"], folder, "pdfinfo")
        if process.returncode or not re.search(rb"(?m)^Pages:\s*1\s*$", process.stdout):
            raise CandidateError("Expected exactly one PDF page:\n" + diagnostics(process))
        pdf_info_text = process.stdout.decode("utf-8", "replace")
        pdf_fonts = sorted(set(PDF_FONT_RE.findall(pdf_info_text)))
        meta["pdf_fonts"] = pdf_fonts
        cm_leaks = [font for font in pdf_fonts if CM_FALLBACK_RE.search(font)]
        if cm_leaks:
            raise CandidateError(
                f"Detected Computer Modern fallback font(s) in PDF: {', '.join(cm_leaks)}. "
                "Load unicode-math with \\setmathfont{latinmodern-math.otf} and bind Times New Roman "
                "for latin/num/operators (+-=()[]/<>±×÷°−≤≥≠≈)."
            )
        meta["compile_ok"] = True
        process, meta["dvisvgm_seconds"] = run_process(
            [TEX_BIN / "dvisvgm.exe", "--pdf", "--no-fonts", "--exact-bbox", "--precision=4",
             "-o", "dvisvgm.svg", "figure.pdf"], folder, "dvisvgm",
        )
        if process.returncode:
            raise CandidateError("dvisvgm:\n" + diagnostics(process))
        original = (folder / "dvisvgm.svg").read_bytes()
        meta["raw_dvisvgm_svg_bytes"] = len(original)
        # Strip the single declaration generated by dvisvgm before strict validation.
        raw = normalize_svg(re.sub(rb"^\s*<\?xml [^?]*\?>", b"", original, count=1))
        (folder / "raw.svg").write_bytes(raw)
        box, raster = render(raw, folder, runtime, "raw")
        selected = raw
        try:
            process, meta["svgo_seconds"] = run_process(["node", OPTIMIZER], folder, "svgo", raw)
            if process.returncode:
                raise CandidateError(diagnostics(process))
            candidate = normalize_svg(process.stdout)
            (folder / "optimized.svg").write_bytes(candidate)
            candidate_box, candidate_raster = render(candidate, folder, runtime, "optimized")
            meta["optimized_svg_bytes"] = len(candidate)
            if candidate_box != box or candidate_raster.size != raster.size:
                raise CandidateError("SVGO viewport geometry changed")
            diff = ImageChops.difference(raster, candidate_raster)
            r, g, b = diff.split()
            bins = ImageChops.lighter(ImageChops.lighter(r, g), b).histogram()
            changed = sum(bins[25:]) / (raster.width * raster.height)
            mean = max(ImageStat.Stat(diff).mean)
            meta.update(svgo_changed_fraction_over_24=changed, svgo_mean_channel_difference=mean)
            if changed > .002 or mean > .25:
                raise CandidateError("SVGO raster difference over threshold")
            if len(candidate) >= len(raw):
                raise CandidateError("SVGO normalized output is not smaller")
            selected, raster = candidate, candidate_raster
            meta["optimization"] = "app_safe_p4"
        except CandidateError as exc:
            meta["optimization"] = f"raw retained: {exc}"
        (folder / "figure.svg").write_bytes(selected)
        raster.save(folder / "rendered.png")
        meta.update(svg_ok=True, final_svg_bytes=len(selected), svg_viewbox=list(map(decimal_text, box)),
                    svg_has_text_tag=False)
    except CandidateError as exc:
        meta["failure"] = str(exc)
    compare_png(qid, number, png, folder, raster if meta["svg_ok"] else None)
    return meta
