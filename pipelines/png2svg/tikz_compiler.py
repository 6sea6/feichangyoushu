"""Convert one untrusted candidate to a validated, outlined SVG and its Edge raster."""

from __future__ import annotations

import atexit
import base64
from decimal import Decimal, InvalidOperation
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import threading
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
LM_MATH_RE = re.compile(r"(?:LatinModernMath|LMMath|CM(?:R|MI|SY|EX|BX|TI|TT|SS)|LMRoman)", re.I)
TNR_REQUIRED_GLYPHS = set(
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+-−=()[].,°±×÷≤≥≠≈"
)


def detect_math_font_glyph_leaks(pdf_path, *, env=None):
    """Inspect per-glyph PDF font attribution to catch TNR-bound chars leaking into LatinModernMath/CM."""
    leaks = {}
    try:
        import fitz  # PyMuPDF

        with fitz.open(pdf_path) as doc:
            if len(doc) < 1:
                return {}
            raw = doc[0].get_text("rawdict")
            for block in raw.get("blocks", []):
                for line in block.get("lines", []):
                    for span in line.get("spans", []):
                        font_name = span.get("font", "")
                        if not LM_MATH_RE.search(font_name):
                            continue
                        for ch in span.get("chars", []):
                            c = ch.get("c", "")
                            if c in TNR_REQUIRED_GLYPHS:
                                leaks.setdefault(font_name, set()).add(c)
        return {k: sorted(v) for k, v in leaks.items()}
    except Exception:
        pass
    # Fallback via mutool draw -F stext (same MuPDF engine; works in venvs without PyMuPDF).
    if not Path(MUTOOL).is_file():
        return {}
    try:
        flags = subprocess.CREATE_NO_WINDOW if hasattr(subprocess, "CREATE_NO_WINDOW") else 0
        proc = subprocess.run(
            [str(MUTOOL), "draw", "-q", "-F", "stext", "-o", "-", str(pdf_path), "1"],
            capture_output=True,
            timeout=30,
            env=env,
            creationflags=flags,
        )
        if proc.returncode != 0 or not proc.stdout:
            return {}
        root = ET.fromstring(proc.stdout)
        for font_el in root.iter("font"):
            font_name = font_el.get("name", "")
            if not LM_MATH_RE.search(font_name):
                continue
            for char_el in font_el.iter("char"):
                c = char_el.get("c", "")
                if c in TNR_REQUIRED_GLYPHS:
                    leaks.setdefault(font_name, set()).add(c)
    except Exception:
        return {}
    return {k: sorted(v) for k, v in leaks.items()}


class CandidateError(ValueError):
    pass


def build_runtime_env(runtime, base_env=None):
    """Build an isolated subprocess environment dict without mutating global os.environ."""
    runtime = Path(runtime)
    runtime.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ if base_env is None else base_env)
    for name in ("TEMP", "TMP", "TMPDIR", "TEXMFVAR", "TEXMFCACHE", "TEXMFCONFIG", "TEXMFOUTPUT"):
        folder = runtime / ("temp" if name in {"TEMP", "TMP", "TMPDIR"} else name)
        folder.mkdir(exist_ok=True)
        env[name] = str(folder)
    # Without the pilot tree, leave the user's TeX distribution defaults intact.
    if TEXMFHOME.is_dir() or _override("TEXMFHOME"):
        env["TEXMFHOME"] = str(TEXMFHOME)
    env.update(
        openin_any="p",
        openout_any="p",
        MKTEXPK="0",
        MKTEXTFM="0",
        PYTHONUTF8="1",
        PYTHONDONTWRITEBYTECODE="1",
        NODE_DISABLE_COMPILE_CACHE="1",
    )
    mutool_dir = str(MUTOOL.parent)
    current_path = env.get("PATH", "")
    parts = current_path.split(os.pathsep) if current_path else []
    if not parts or parts[0].casefold() != mutool_dir.casefold():
        env["PATH"] = mutool_dir + (os.pathsep + current_path if current_path else "")
    return env


def configure_runtime(runtime, base_env=None):
    """Prepare runtime directories and return an explicit subprocess env dict (zero os.environ mutation)."""
    return build_runtime_env(runtime, base_env=base_env)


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


SVG_TRIM_MARGIN_PT = Decimal("0.75")  # Exact 1.0 CSS px at 96 dpi (1 pt = 4/3 px)


def decimal_text(value):
    return format(value.normalize(), "f")


def normalize_svg(data):
    root, values = svg_root(data)
    root.set("width", decimal_text(values[2]) + "pt")
    root.set("height", decimal_text(values[3]) + "pt")
    return ET.tostring(root, encoding="utf-8")


def trim_svg_viewbox(data, box, raster, margin_pt=SVG_TRIM_MARGIN_PT):
    """Tighten SVG root viewBox to actual rendered ink bbox + margin_pt (default 0.75pt = 1px)."""
    r, g, b = raster.convert("RGB").split()
    mn = ImageChops.darker(ImageChops.darker(r, g), b)
    ink = mn.point(lambda v: 255 if v < 252 else 0).getbbox()
    if ink is None:
        return data, False
    ix0, iy0, ix1, iy1 = ink
    rw, rh = Decimal(raster.width), Decimal(raster.height)
    vx, vy, vw, vh = box
    margin = Decimal(str(margin_pt))
    ux0 = vx + (Decimal(ix0) / rw) * vw
    uy0 = vy + (Decimal(iy0) / rh) * vh
    ux1 = vx + (Decimal(ix1) / rw) * vw
    uy1 = vy + (Decimal(iy1) / rh) * vh
    nx0 = max(vx, ux0 - margin).quantize(Decimal("0.0001"))
    ny0 = max(vy, uy0 - margin).quantize(Decimal("0.0001"))
    nx1 = min(vx + vw, ux1 + margin).quantize(Decimal("0.0001"))
    ny1 = min(vy + vh, uy1 + margin).quantize(Decimal("0.0001"))
    nw = (nx1 - nx0).quantize(Decimal("0.0001"))
    nh = (ny1 - ny0).quantize(Decimal("0.0001"))
    if nw <= 0 or nh <= 0:
        return data, False
    # Skip no-op micro-adjustments (< 0.25pt on all four edges)
    if (nx0 - vx < Decimal("0.25") and ny0 - vy < Decimal("0.25")
            and (vx + vw) - nx1 < Decimal("0.25") and (vy + vh) - ny1 < Decimal("0.25")):
        return data, False
    root, _ = svg_root(data)
    root.set("viewBox", f"{decimal_text(nx0)} {decimal_text(ny0)} {decimal_text(nw)} {decimal_text(nh)}")
    root.set("width", decimal_text(nw) + "pt")
    root.set("height", decimal_text(nh) + "pt")
    return ET.tostring(root, encoding="utf-8"), True


def trim_svg_1px_fitz(data, margin_pt=SVG_TRIM_MARGIN_PT, *, dpi=384, folder=None, env=None):
    """Trim outer SVG whitespace to margin_pt (default 0.75pt = 1px) via PyMuPDF or MuPDF CLI (zero Edge)."""
    norm = normalize_svg(re.sub(rb"^\s*<\?xml [^?]*\?>", b"", data, count=1))
    box = validate_svg(norm)
    raster = None
    try:
        import fitz  # PyMuPDF

        doc = fitz.open(stream=norm, filetype="svg")
        try:
            if len(doc) < 1:
                return norm, False
            pix = doc[0].get_pixmap(dpi=dpi, alpha=False)
            raster = Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
        finally:
            doc.close()
    except ImportError:
        if not Path(MUTOOL).is_file():
            raise
        stage = Path(folder) if folder is not None else Path((env or os.environ).get("TEMP") or SCRATCH / "tmp")
        stage.mkdir(parents=True, exist_ok=True)
        tmp_svg = stage / f".fitz_trim_{os.getpid()}_{time.time_ns()}.svg"
        try:
            tmp_svg.write_bytes(norm)
            flags = subprocess.CREATE_NO_WINDOW if hasattr(subprocess, "CREATE_NO_WINDOW") else 0
            proc = subprocess.run(
                [str(MUTOOL), "draw", "-q", "-r", str(int(dpi)), "-F", "png", "-o", "-", str(tmp_svg), "1"],
                capture_output=True,
                timeout=30,
                env=env,
                creationflags=flags,
            )
            if proc.returncode != 0 or not proc.stdout:
                raise RuntimeError(f"mutool SVG render failed: {proc.stderr.decode('utf-8', 'replace')[:300]}")
            with Image.open(io.BytesIO(proc.stdout)) as opened:
                raster = opened.convert("RGB")
        finally:
            tmp_svg.unlink(missing_ok=True)
    return trim_svg_viewbox(norm, box, raster, margin_pt=margin_pt)


def trim_svg_bytes(data, folder, runtime, margin_pt=SVG_TRIM_MARGIN_PT, *, env=None):
    """Normalize root dimensions and trim outer whitespace of an existing safe SVG to margin_pt."""
    raw = normalize_svg(re.sub(rb"^\s*<\?xml [^?]*\?>", b"", data, count=1))
    try:
        return trim_svg_1px_fitz(raw, margin_pt=margin_pt, folder=folder, env=env)
    except CandidateError:
        raise
    except Exception:
        box, raster = render(raw, folder, runtime, "trim_in", env=env)
        return trim_svg_viewbox(raw, box, raster, margin_pt=margin_pt)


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


def run_process(args, folder, name, data=None, timeout=90, edge=False, env=None):
    started = time.monotonic()
    try:
        result = subprocess.run(
            args,
            cwd=folder,
            input=data,
            capture_output=True,
            timeout=timeout,
            env=env,
            creationflags=subprocess.CREATE_NO_WINDOW if edge else 0,
        )
    except subprocess.TimeoutExpired as exc:
        raise CandidateError(f"{name} exceeded {timeout} seconds") from exc
    (folder / f"{name}.stdout").write_bytes(result.stdout)
    (folder / f"{name}.stderr").write_bytes(result.stderr)
    return result, round(time.monotonic() - started, 2)


_SVGO_TLS = threading.local()
_SVGO_LOCK = threading.Lock()
_SVGO_DAEMONS: list["_SvgoDaemon"] = []


class _SvgoDaemon:
    """Persistent `node optimize-svg.mjs --json-lines` worker for one thread."""

    def __init__(self, optimizer: Path, env: dict[str, str] | None):
        self.optimizer = Path(optimizer)
        self.env = dict(os.environ if env is None else env)
        self.env.setdefault("NODE_DISABLE_COMPILE_CACHE", "1")
        self.key = (str(self.optimizer), self.env.get("MATH_BANK_SVGO_MODULE", ""))
        self.proc: subprocess.Popen | None = None

    def _start(self, timeout: float) -> None:
        self.close()
        flags = subprocess.CREATE_NO_WINDOW if hasattr(subprocess, "CREATE_NO_WINDOW") else 0
        proc = subprocess.Popen(
            ["node", str(self.optimizer), "--json-lines"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            env=self.env,
            creationflags=flags,
        )
        self.proc = proc
        ready = self._readline(timeout)
        if ready.strip() != "true":
            err = self._drain_stderr()
            self.close()
            raise RuntimeError(f"SVGO daemon failed readiness handshake: {ready!r} {err}".strip())

    def _readline(self, timeout: float) -> str:
        proc = self.proc
        if proc is None or proc.stdout is None:
            raise RuntimeError("SVGO daemon is not running")
        timed_out = False

        def _kill():
            nonlocal timed_out
            timed_out = True
            try:
                proc.kill()
            except OSError:
                pass

        timer = threading.Timer(timeout, _kill)
        timer.daemon = True
        timer.start()
        try:
            line = proc.stdout.readline()
        finally:
            timer.cancel()
        if timed_out:
            self.close()
            raise TimeoutError(f"svgo daemon exceeded {timeout} seconds")
        if not line:
            err = self._drain_stderr()
            self.close()
            raise RuntimeError(f"SVGO daemon exited unexpectedly: {err}".strip())
        return line

    def _drain_stderr(self) -> str:
        proc = self.proc
        if proc is None or proc.stderr is None:
            return ""
        try:
            if proc.poll() is not None:
                return (proc.stderr.read() or "").strip()[:400]
        except OSError:
            pass
        return ""

    def optimize(self, svg_text: str, *, timeout: float = 30.0) -> str | None:
        if self.proc is None or self.proc.poll() is not None:
            self._start(timeout)
        assert self.proc is not None and self.proc.stdin is not None
        payload = json.dumps(svg_text, ensure_ascii=False) + "\n"
        self.proc.stdin.write(payload)
        self.proc.stdin.flush()
        reply = self._readline(timeout)
        return json.loads(reply)

    def close(self) -> None:
        proc = self.proc
        self.proc = None
        if proc is None:
            return
        for stream in (proc.stdin, proc.stdout, proc.stderr):
            if stream is not None:
                try:
                    stream.close()
                except OSError:
                    pass
        try:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2.0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=2.0)
        except OSError:
            pass


def close_svgo_daemons() -> None:
    """Shut down all persistent SVGO daemon subprocesses cleanly."""
    with _SVGO_LOCK:
        daemons = list(_SVGO_DAEMONS)
        _SVGO_DAEMONS.clear()
    for daemon in daemons:
        daemon.close()


atexit.register(close_svgo_daemons)


def _thread_svgo_daemon(optimizer: Path, env: dict[str, str] | None) -> _SvgoDaemon:
    opt = Path(optimizer)
    mod = (env or os.environ).get("MATH_BANK_SVGO_MODULE", "")
    key = (str(opt), mod)
    daemon = getattr(_SVGO_TLS, "daemon", None)
    if daemon is not None and daemon.key != key:
        daemon.close()
        daemon = None
    if daemon is None:
        daemon = _SvgoDaemon(opt, env)
        _SVGO_TLS.daemon = daemon
        with _SVGO_LOCK:
            _SVGO_DAEMONS.append(daemon)
    return daemon


def optimize_svg_bytes(raw, folder=None, *, env=None, optimizer=None, timeout=30.0, use_daemon=True):
    """Optimize SVG bytes via persistent `--json-lines` SVGO daemon with automatic restart & one-shot fallback."""
    opt_path = Path(optimizer) if optimizer is not None else Path(OPTIMIZER)
    started = time.monotonic()
    if use_daemon and opt_path.is_file():
        svg_text = raw.decode("utf-8")
        daemon = _thread_svgo_daemon(opt_path, env)
        for attempt in range(2):
            try:
                result = daemon.optimize(svg_text, timeout=timeout)
                elapsed = round(time.monotonic() - started, 2)
                if result is None:
                    raise CandidateError("SVGO rejected SVG")
                return result.encode("utf-8"), elapsed
            except CandidateError:
                raise
            except Exception:
                daemon.close()
                if attempt == 0:
                    continue
                break
    # Clean one-shot fallback (also used when use_daemon=False or optimizer doesn't support --json-lines).
    if folder is not None:
        process, elapsed = run_process(["node", opt_path], folder, "svgo", raw, timeout=timeout, env=env)
        if process.returncode:
            raise CandidateError(diagnostics(process))
        return process.stdout, elapsed
    try:
        proc = subprocess.run(
            ["node", str(opt_path)],
            input=raw,
            capture_output=True,
            timeout=timeout,
            env=env,
            creationflags=subprocess.CREATE_NO_WINDOW if hasattr(subprocess, "CREATE_NO_WINDOW") else 0,
        )
    except subprocess.TimeoutExpired as exc:
        raise CandidateError(f"svgo exceeded {timeout} seconds") from exc
    elapsed = round(time.monotonic() - started, 2)
    if proc.returncode:
        raise CandidateError(diagnostics(proc))
    return proc.stdout, elapsed


def _cleanup_dir(path: Path) -> None:
    for _ in range(4):
        if not path.exists():
            return
        shutil.rmtree(path, ignore_errors=True)
        if not path.exists():
            return
        time.sleep(0.05)


def diagnostics(result, contextual=False):
    lines = (result.stdout + b"\n" + result.stderr).decode("utf-8", "replace").strip().splitlines()
    if contextual:
        nearby = next((i for i, line in enumerate(lines) if re.search(r"\.tex:\d+:|^!", line)), None)
        if nearby is not None:
            lines = lines[max(0, nearby - 2):nearby + 12]
    return "\n".join(lines[-30:])[-5000:]


def fit_size(size, limit=1350):
    return tuple(max(1, round(float(x / max(size)) * limit)) for x in size)


def edge_screenshot(html, screenshot, profile, width, height, *, env=None):
    screenshot.unlink(missing_ok=True)
    result, _ = run_process(
        [EDGE, "--headless=new", "--disable-gpu", "--disable-background-networking",
         "--disable-crash-reporter", "--disable-breakpad", "--disable-extensions", "--no-first-run",
         "--no-default-browser-check", "--force-device-scale-factor=1", "--hide-scrollbars",
         f"--user-data-dir={profile}", f"--window-size={width},{height}",
         f"--screenshot={screenshot}", html.as_uri()],
        screenshot.parent, screenshot.stem + ".edge", timeout=50, edge=True, env=env,
    )
    if result.returncode or not screenshot.is_file():
        raise CandidateError(f"Edge screenshot failed: {diagnostics(result)}")


def render(svg, folder, runtime, name, *, env=None, profile_dir=None):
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
    own_profile = profile_dir is None
    profile = Path(profile_dir) if profile_dir is not None else (folder / f".edge-profile-{name}")
    runtime_env = env if env is not None else build_runtime_env(runtime)
    try:
        edge_screenshot(html, screenshot, profile, max(width + 40, 600), max(height + 180, 600), env=runtime_env)
        with Image.open(screenshot) as image:
            if image.width < width or image.height < height:
                raise CandidateError(f"Edge bitmap {image.size} smaller than SVG viewport {width}x{height}")
            raster = image.crop((0, 0, width, height)).convert("RGB")
        if raster.convert("L").getextrema()[0] > 245:
            raise CandidateError("SVG renders blank")
        html.unlink()
        screenshot.unlink()
        return values, raster
    finally:
        if own_profile:
            _cleanup_dir(profile)


def _trim_display_white_margin(image):
    """Trim pure-white outer scan margin on the compare_png display copy only (never alters disk source)."""
    rgb = image.convert("RGB")
    w, h = rgb.size
    if w < 16 or h < 16:
        return rgb
    r, g, b = rgb.split()
    mn = ImageChops.darker(ImageChops.darker(r, g), b)
    # Only trim when the outer border ring itself is clean white (never crop tinted/full-bleed boxes).
    ring = (
        list(mn.crop((0, 0, w, 1)).getdata())
        + list(mn.crop((0, h - 1, w, h)).getdata())
        + list(mn.crop((0, 0, 1, h)).getdata())
        + list(mn.crop((w - 1, 0, w, h)).getdata())
    )
    if sum(v >= 246 for v in ring) / len(ring) < 0.95:
        return rgb
    ink = mn.point(lambda v: 255 if v < 246 else 0).getbbox()
    if ink is None:
        return rgb
    x0, y0, x1, y1 = ink
    span = max(x1 - x0, y1 - y0)
    pad = max(1, round(span / 1350))
    box = (max(0, x0 - pad), max(0, y0 - pad), min(w, x1 + pad), min(h, y1 + pad))
    if box == (0, 0, w, h) or box[2] - box[0] < 8 or box[3] - box[1] < 8:
        return rgb
    return rgb.crop(box)


def compare_png(qid, number, png, folder, rendered=None):
    with Image.open(png) as image:
        rgba = image.convert("RGBA")
    source = Image.new("RGB", rgba.size, "white")
    source.paste(rgba, mask=rgba.getchannel("A"))
    source = _trim_display_white_margin(source)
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


def _parse_color_rgb(raw):
    s = (raw or "").strip().lower()
    if not s or s in ("none", "transparent"):
        return None
    named = {
        "black": (0, 0, 0), "currentcolor": (0, 0, 0), "white": (255, 255, 255),
        "red": (255, 0, 0), "blue": (0, 0, 255), "green": (0, 128, 0),
        "gray": (128, 128, 128), "grey": (128, 128, 128), "silver": (192, 192, 192),
        "lightgray": (211, 211, 211), "lightgrey": (211, 211, 211),
    }
    if s in named:
        return named[s]
    if s.startswith("#"):
        h = s[1:]
        if len(h) == 3 and all(c in "0123456789abcdef" for c in h):
            return tuple(int(c * 2, 16) for c in h)
        if len(h) == 6 and all(c in "0123456789abcdef" for c in h):
            return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))
    m = re.match(r"rgb\(\s*([\d.]+)%?\s*[,\s]\s*([\d.]+)%?\s*[,\s]\s*([\d.]+)%?\s*\)", s)
    if m:
        pct = "%" in s
        return tuple(int(round(float(g) * (2.55 if pct else 1.0))) for g in m.groups())
    return (0, 0, 0)


def _approx_path_len(d):
    import math
    tokens = re.findall(r"[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?", d or "")
    i, cmd, cx, cy, sx, sy, total = 0, "", 0.0, 0.0, 0.0, 0.0, 0.0
    def nf():
        nonlocal i
        v = float(tokens[i]); i += 1; return v
    while i < len(tokens):
        if tokens[i].isalpha():
            cmd = tokens[i]; i += 1
        try:
            if cmd in ("Z", "z"):
                total += math.hypot(sx - cx, sy - cy); cx, cy = sx, sy; cmd = ""
            elif cmd in ("M", "m"):
                x, y = nf(), nf()
                if cmd == "m": x += cx; y += cy
                cx = sx = x; cy = sy = y; cmd = "L" if cmd == "M" else "l"
            elif cmd in ("L", "l", "T", "t"):
                x, y = nf(), nf()
                if cmd in ("l", "t"): x += cx; y += cy
                total += math.hypot(x - cx, y - cy); cx, cy = x, y
            elif cmd in ("H", "h"):
                x = nf() + (cx if cmd == "h" else 0.0); total += abs(x - cx); cx = x
            elif cmd in ("V", "v"):
                y = nf() + (cy if cmd == "v" else 0.0); total += abs(y - cy); cy = y
            elif cmd in ("C", "c"):
                x1, y1, x2, y2, x, y = nf(), nf(), nf(), nf(), nf(), nf()
                if cmd == "c": x1 += cx; y1 += cy; x2 += cx; y2 += cy; x += cx; y += cy
                total += 0.5 * (math.hypot(x - cx, y - cy) + math.hypot(x1 - cx, y1 - cy) + math.hypot(x2 - x1, y2 - y1) + math.hypot(x - x2, y - y2))
                cx, cy = x, y
            elif cmd in ("S", "s", "Q", "q"):
                x1, y1, x, y = nf(), nf(), nf(), nf()
                if cmd in ("s", "q"): x1 += cx; y1 += cy; x += cx; y += cy
                total += 0.5 * (math.hypot(x - cx, y - cy) + math.hypot(x1 - cx, y1 - cy) + math.hypot(x - x1, y - y1))
                cx, cy = x, y
            elif cmd in ("A", "a"):
                _, _, _, _, _, x, y = nf(), nf(), nf(), nf(), nf(), nf(), nf()
                if cmd == "a": x += cx; y += cy
                total += math.hypot(x - cx, y - cy) * 1.15; cx, cy = x, y
            else:
                break
        except (IndexError, ValueError):
            break
    return total


def svg_metrics(data):
    """Measure primary geometric stroke (honoring <g> inheritance, excluding white knockouts/grids)
    and test linear transforms for anisotropy/shear."""
    import math
    root = ET.fromstring(data)
    box = list(map(float, re.split(r"[\s,]+", root.attrib["viewBox"].strip())))
    vw, vh = box[2], box[3]
    distorted = root.get("preserveAspectRatio") == "none"
    primary_buckets = {}
    fallback_buckets = {}

    def node_style(node):
        out = {}
        for part in (node.get("style") or "").split(";"):
            if ":" in part:
                k, v = part.split(":", 1)
                out[k.strip().lower()] = v.strip()
        for k in ("stroke", "stroke-width", "stroke-dasharray", "stroke-opacity", "opacity"):
            if k in node.attrib:
                out[k] = node.attrib[k].strip()
        return out

    def walk(node, inh, scale):
        nonlocal distorted
        tag = node.tag.rsplit("}", 1)[-1].lower()
        if tag in ("defs", "clippath", "mask", "pattern", "marker", "style"):
            return
        st = dict(inh)
        st.update(node_style(node))
        cur_scale = scale
        for kind, args in re.findall(r"(matrix|scale|skewX|skewY)\s*\((.*?)\)", node.get("transform", "")):
            values = [float(x) for x in re.split(r"[\s,]+", args.strip()) if x]
            if kind == "matrix" and len(values) >= 4:
                a, b, c, d = values[:4]
                sx, sy = math.hypot(a, b), math.hypot(c, d)
                distorted |= not math.isclose(sx, sy, rel_tol=0.001) or abs(a * c + b * d) > 0.001 * max(a * a + b * b, c * c + d * d)
                cur_scale *= 0.5 * (sx + sy)
            elif kind == "scale" and values:
                sx, sy = abs(values[0]), abs(values[-1])
                distorted |= not math.isclose(sx, sy, rel_tol=0.001)
                cur_scale *= 0.5 * (sx + sy)
            elif values:
                distorted |= bool(values[0])
        if tag in ("path", "line", "polyline", "polygon", "rect", "circle", "ellipse"):
            rgb = _parse_color_rgb(st.get("stroke", "none"))
            try:
                op = float(st.get("opacity", "1")) * float(st.get("stroke-opacity", "1"))
            except ValueError:
                op = 1.0
            if rgb is not None and not all(c >= 245 for c in rgb) and op > 0.05:
                sw_s = st.get("stroke-width", "1")
                m = re.fullmatch(r"(\d*\.?\d+)(pt|px)?", sw_s)
                if m:
                    sw = float(m.group(1)) * (4.0 / 3.0 if m.group(2) == "pt" else 1.0)
                    eff = round(sw * cur_scale, 4)
                    if eff > 0:
                        if tag == "path":
                            plen = _approx_path_len(node.get("d", "")) * cur_scale
                        elif tag == "line":
                            plen = math.hypot(float(node.get("x2", 0)) - float(node.get("x1", 0)),
                                              float(node.get("y2", 0)) - float(node.get("y1", 0))) * cur_scale
                        elif tag == "rect":
                            plen = 2 * (abs(float(node.get("width", 0))) + abs(float(node.get("height", 0)))) * cur_scale
                        elif tag == "circle":
                            plen = 2 * math.pi * abs(float(node.get("r", 0))) * cur_scale
                        elif tag == "ellipse":
                            plen = math.pi * (abs(float(node.get("rx", 0))) + abs(float(node.get("ry", 0)))) * cur_scale
                        else:
                            pts = [float(x) for x in re.findall(r"[-+]?(?:\d+\.?\d*|\.\d+)", node.get("points", ""))]
                            plen = sum(math.hypot(pts[j + 2] - pts[j], pts[j + 3] - pts[j + 1]) for j in range(0, len(pts) - 3, 2)) * cur_scale
                        for bucket in (fallback_buckets,):
                            tlen, mlen = bucket.get(eff, (0.0, 0.0))
                            bucket[eff] = (tlen + plen, max(mlen, plen))
                        dash = (st.get("stroke-dasharray") or "none").lower()
                        is_dashed = dash not in ("none", "", "0")
                        chroma = max(rgb) - min(rgb)
                        lum = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]
                        is_light_gray = chroma <= 18 and lum >= 155
                        if not is_dashed and not is_light_gray:
                            tlen, mlen = primary_buckets.get(eff, (0.0, 0.0))
                            primary_buckets[eff] = (tlen + plen, max(mlen, plen))
        for child in node:
            walk(child, st, cur_scale)

    walk(root, {}, 1.0)
    chosen = primary_buckets or fallback_buckets
    main_stroke = None
    if chosen:
        total_len = sum(v[0] for v in chosen.values())
        diag = max(vw, vh)
        substantive = {
            k: v for k, v in chosen.items()
            if (total_len > 0 and v[0] >= 0.12 * total_len and v[1] >= 0.12 * diag)
            or (total_len > 0 and v[0] >= 0.25 * total_len)
        }
        pool = substantive or chosen
        main_stroke = max(pool.keys())
    return dict(viewBox=box, strokeBands=sorted(fallback_buckets.keys()), mainStroke=main_stroke, nonUniform=distorted)


def compile_round(qid, number, png, reply, folder, runtime):
    meta = {"compile_ok": False, "svg_ok": False}
    raster = None
    env = build_runtime_env(runtime)
    try:
        (folder / "figure.tex").write_text(extract_tex(reply), encoding="utf-8")
        process, meta["tex_seconds"] = run_process(
            [TEX_BIN / "xelatex.exe", "-no-shell-escape", "-interaction=nonstopmode",
             "-file-line-error", "-halt-on-error", "-output-directory=.", "figure.tex"],
            folder, "xelatex", env=env,
        )
        if process.returncode:
            raise CandidateError("XeLaTeX:\n" + diagnostics(process, contextual=True))
        process, _ = run_process([MUTOOL, "info", "-F", "figure.pdf"], folder, "pdfinfo", env=env)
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
                "for latin/num/operators (+-=()[]/<>±×÷°−≤≥≠≈, including \\minus,\\pm,\\times,\\div,\\leq,\\geq,\\ne,\\approx)."
            )
        glyph_leaks = detect_math_font_glyph_leaks(folder / "figure.pdf", env=env)
        if glyph_leaks:
            meta["glyph_font_leaks"] = glyph_leaks
            detail = "; ".join(f"{f}: {''.join(chars)}" for f, chars in sorted(glyph_leaks.items()))
            raise CandidateError(
                f"Detected Times New Roman-bound glyph(s) leaking into math fallback font ({detail}). "
                "Include \\minus,\\pm,\\times,\\div,\\leq,\\geq,\\ne,\\approx in "
                "\\setmathfont{Times New Roman}[range={...}] or use fontspec text mode for negative ticks."
            )
        meta["compile_ok"] = True
        process, meta["dvisvgm_seconds"] = run_process(
            [TEX_BIN / "dvisvgm.exe", "--pdf", "--no-fonts", "--exact-bbox", "--precision=4",
             "-o", "dvisvgm.svg", "figure.pdf"], folder, "dvisvgm", env=env,
        )
        if process.returncode:
            raise CandidateError("dvisvgm:\n" + diagnostics(process))
        original = (folder / "dvisvgm.svg").read_bytes()
        meta["raw_dvisvgm_svg_bytes"] = len(original)
        # Strip the single declaration generated by dvisvgm before strict validation.
        raw = normalize_svg(re.sub(rb"^\s*<\?xml [^?]*\?>", b"", original, count=1))
        validate_svg(raw)
        try:
            trimmed_raw, trimmed = trim_svg_1px_fitz(raw, folder=folder, env=env)
            if trimmed:
                raw = trimmed_raw
            box, raster = render(raw, folder, runtime, "raw_trimmed" if trimmed else "raw", env=env)
        except CandidateError:
            raise
        except Exception:
            box, raster = render(raw, folder, runtime, "raw", env=env)
            trimmed_raw, trimmed = trim_svg_viewbox(raw, box, raster)
            if trimmed:
                raw = trimmed_raw
                box, raster = render(raw, folder, runtime, "raw_trimmed", env=env)
        meta["svg_trimmed_1px"] = trimmed
        (folder / "raw.svg").write_bytes(raw)
        selected = raw
        try:
            opt_bytes, meta["svgo_seconds"] = optimize_svg_bytes(raw, folder, env=env)
            candidate = normalize_svg(opt_bytes)
            (folder / "optimized.svg").write_bytes(candidate)
            meta["optimized_svg_bytes"] = len(candidate)
            # Check size reduction BEFORE invoking Edge on optimized.svg (saves 1 Edge launch when not smaller).
            if len(candidate) >= len(raw):
                raise CandidateError("SVGO normalized output is not smaller")
            candidate_box, candidate_raster = render(candidate, folder, runtime, "optimized", env=env)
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
            selected, raster = candidate, candidate_raster
            meta["optimization"] = "app_safe_p4"
        except CandidateError as exc:
            meta["optimization"] = f"raw retained: {exc}"
        metrics = svg_metrics(selected)
        if metrics["nonUniform"]:
            raise CandidateError("SVG contains non-uniform scaling or shear transform; keep equal x/y scale.")
        (folder / "figure.svg").write_bytes(selected)
        raster.save(folder / "rendered.png")
        meta.update(metrics=metrics, svg_ok=True, final_svg_bytes=len(selected), svg_viewbox=list(map(decimal_text, box)),
                    svg_has_text_tag=False)
    except CandidateError as exc:
        meta["failure"] = str(exc)
    compare_png(qid, number, png, folder, raster if meta["svg_ok"] else None)
    return meta
