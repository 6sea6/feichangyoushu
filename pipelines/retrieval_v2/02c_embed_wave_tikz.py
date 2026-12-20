import base64
from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any
from PIL import Image, ImageChops, ImageDraw, ImageStat
from common import *
from answers import collect, MARK, SVG_BLOCK, SVG_START
from tikz_svg_flattener import flatten_tikz_svg, resolve_print_attrs

TRIM_POLICY_VERSION = "ink_lt252_margin_0.75pt_v1"
APPROVAL_RULES_VERSION = "visual_review_v1"
PROOF_DPI = 300
DEFAULT_COMPILE_WORKERS = 4
_TC_LOAD_LOCK = threading.Lock()
_TC_MODULE_CACHE: Any = None
_FALLBACK_LM_MATH_RE = re.compile(r"(?:LatinModernMath|LMMath|CM(?:R|MI|SY|EX|BX|TI|TT|SS)|LMRoman)", re.I)
_FALLBACK_TNR_GLYPHS = set(
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+-−=()[].,°±×÷≤≥≠≈"
)


def _canon_sha(obj: Any) -> str:
    return hashlib.sha256(
        json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
    ).hexdigest()


def embed_question_figures(
    html: str,
    rendered_slots: list[tuple[str, str]],
    *,
    allow_legacy_append: bool = False,
    strict_exact_slots: bool = False,
) -> str:
    """Replace exact <!--TIKZ:<slot>--> placeholders (or handwritten <svg> in single-slot legacy mode).

    Raises ValueError on any missing, extra, duplicate, or unmatched slot instead of silently
    deleting placeholders or collapsing multiple subquestion figures into one.
    """
    if not rendered_slots:
        return html
    slot_map: dict[str, str] = {}
    for slot, flat_svg in rendered_slots:
        if slot in slot_map:
            raise ValueError(f"Duplicate rendered slot {slot!r}")
        slot_map[slot] = flat_svg

    placeholder_matches = list(MARK.finditer(html))
    if placeholder_matches:
        tokens = [m.group(1).strip() for m in placeholder_matches]
        if len(tokens) != len(set(tokens)):
            raise ValueError(f"Duplicate TIKZ placeholders in HTML: {tokens}")
        if len(tokens) != len(slot_map):
            raise ValueError(
                f"Placeholder count ({len(tokens)}: {tokens}) != rendered figure count ({len(slot_map)}: {sorted(slot_map)})"
            )
        if not strict_exact_slots and len(tokens) == 1 and tokens[0] not in slot_map:
            only_svg = next(iter(slot_map.values()))
            html = MARK.sub(lambda _m: only_svg, html, count=1)
        else:
            missing = set(tokens) - set(slot_map)
            extra = set(slot_map) - set(tokens)
            if missing or extra:
                raise ValueError(f"Slot mismatch: missing={sorted(missing)} extra={sorted(extra)}")
            html = MARK.sub(lambda m: slot_map[m.group(1).strip()], html)
    elif not strict_exact_slots and len(rendered_slots) == 1 and SVG_BLOCK.search(html):
        hits = list(SVG_BLOCK.finditer(html))
        if len(hits) != 1:
            raise ValueError(f"Expected 1 handwritten <svg> to replace, found {len(hits)}")
        only_svg = rendered_slots[0][1]
        html = SVG_BLOCK.sub(lambda _m: only_svg, html, count=1)
    elif not strict_exact_slots and allow_legacy_append and len(rendered_slots) == 1:
        html += '<div class="answer-figure">' + rendered_slots[0][1] + "</div>"
    else:
        raise ValueError(
            f"Missing <!--TIKZ:<slot>--> placeholder(s) for rendered figures {sorted(slot_map)}; refusing silent append"
        )

    n_open = len(SVG_START.findall(html))
    n_close = len(re.findall(r"</svg\s*>", html, re.I))
    if n_open != n_close or n_open != len(rendered_slots):
        raise ValueError(f"Embedded SVG count mismatch: open={n_open}, close={n_close}, expected={len(rendered_slots)}")
    if MARK.search(html):
        raise ValueError("Unresolved <!--TIKZ:...--> placeholder remained after embed")
    return html


def _load_tikz_compiler_module():
    global _TC_MODULE_CACHE
    with _TC_LOAD_LOCK:
        if _TC_MODULE_CACHE is not None:
            return _TC_MODULE_CACHE
        compiler_path = PROJECT / "pipelines/png2svg/tikz_compiler.py"
        if not compiler_path.is_file():
            raise FileNotFoundError(f"Missing deterministic TikZ compiler module: {compiler_path}")
        spec = importlib.util.spec_from_file_location("_pkg_v2_tikz_compiler", compiler_path)
        if spec is None or spec.loader is None:
            raise RuntimeError(f"Unable to load {compiler_path}")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        _TC_MODULE_CACHE = mod
        return mod


def _detect_math_font_glyph_leaks(tc_mod, pdf_path: Path, *, env: dict[str, str] | None = None) -> dict[str, list[str]]:
    """Invoke png2svg/tikz_compiler.detect_math_font_glyph_leaks with graceful PyMuPDF fallback."""
    fn = getattr(tc_mod, "detect_math_font_glyph_leaks", None)
    if callable(fn):
        try:
            return fn(pdf_path, env=env) or {}
        except TypeError:
            return fn(pdf_path) or {}
    try:
        import fitz  # type: ignore
    except Exception:
        return {}
    leaks: dict[str, set[str]] = {}
    with fitz.open(pdf_path) as doc:
        if len(doc) < 1:
            return {}
        raw = doc[0].get_text("rawdict")
        for block in raw.get("blocks", []):
            for line in block.get("lines", []):
                for span in line.get("spans", []):
                    font_name = span.get("font", "")
                    if not _FALLBACK_LM_MATH_RE.search(font_name):
                        continue
                    for ch in span.get("chars", []):
                        c = ch.get("c", "")
                        if c in _FALLBACK_TNR_GLYPHS:
                            leaks.setdefault(font_name, set()).add(c)
    return {k: sorted(v) for k, v in leaks.items()}


def _build_tikz_subprocess_env(tc_mod, runtime_dir: Path) -> dict[str, str]:
    """Build an isolated per-figure subprocess env dict without mutating global os.environ."""
    runtime_dir.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    for name in ("TEMP", "TMP", "TMPDIR", "SQLITE_TMPDIR", "TEXMFVAR", "TEXMFCACHE", "TEXMFCONFIG", "TEXMFOUTPUT"):
        folder = runtime_dir / ("temp" if name in {"TEMP", "TMP", "TMPDIR", "SQLITE_TMPDIR"} else name)
        folder.mkdir(exist_ok=True)
        env[name] = str(folder)
    texmfhome = getattr(tc_mod, "TEXMFHOME", None)
    if texmfhome is not None and (Path(texmfhome).is_dir() or os.environ.get("PNG2SVG_TEXMFHOME", "").strip()):
        env["TEXMFHOME"] = str(texmfhome)
    env.update(
        openin_any="p",
        openout_any="p",
        MKTEXPK="0",
        MKTEXTFM="0",
        PYTHONUTF8="1",
        PYTHONDONTWRITEBYTECODE="1",
    )
    mutool = getattr(tc_mod, "MUTOOL", None)
    if mutool is not None:
        env["PATH"] = str(Path(mutool).parent) + os.pathsep + env.get("PATH", "")
    return env


def _run_subproc(
    args: list[Any],
    folder: Path,
    name: str,
    *,
    env: dict[str, str],
    data: bytes | None = None,
    timeout: int = 90,
    edge: bool = False,
) -> tuple[subprocess.CompletedProcess, float]:
    started = time.monotonic()
    try:
        result = subprocess.run(
            [str(a) for a in args],
            cwd=folder,
            input=data,
            capture_output=True,
            timeout=timeout,
            env=env,
            creationflags=subprocess.CREATE_NO_WINDOW if (edge and hasattr(subprocess, "CREATE_NO_WINDOW")) else 0,
        )
    except subprocess.TimeoutExpired as exc:
        raise ValueError(f"{name} exceeded {timeout} seconds") from exc
    (folder / f"{name}.stdout").write_bytes(result.stdout)
    (folder / f"{name}.stderr").write_bytes(result.stderr)
    return result, round(time.monotonic() - started, 2)


def _trim_svg_1px_fitz(
    tc_mod,
    raw: bytes,
    *,
    folder: Path | None = None,
    env: dict[str, str] | None = None,
) -> tuple[bytes, bool, bool]:
    """Trim SVG outer whitespace to 1px (0.75pt) via PyMuPDF/mutool without launching Edge.

    Returns (svg_bytes, trimmed, fitz_used).
    """
    fn = getattr(tc_mod, "trim_svg_1px_fitz", None)
    if callable(fn):
        try:
            try:
                res = fn(raw, folder=folder, env=env)
            except TypeError:
                res = fn(raw)
            if isinstance(res, tuple) and len(res) >= 2:
                return res[0], bool(res[1]), True
        except Exception:
            pass
    try:
        import fitz  # type: ignore
    except Exception:
        return raw, False, False
    try:
        box = tc_mod.validate_svg(raw)
        doc = fitz.open(stream=raw, filetype="svg")
        try:
            pix = doc[0].get_pixmap(dpi=384, alpha=False)
            im = Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
        finally:
            doc.close()
        trimmed_raw, trimmed = tc_mod.trim_svg_viewbox(raw, box, im)
        return trimmed_raw, bool(trimmed), True
    except Exception:
        return raw, False, False


def _edge_render_svg(
    tc_mod,
    svg: bytes,
    folder: Path,
    name: str,
    *,
    env: dict[str, str],
) -> tuple[Any, Image.Image]:
    """Render SVG in headless Edge using a strictly isolated per-render --user-data-dir."""
    values = tc_mod.validate_svg(svg)
    width, height = tc_mod.fit_size(values[2:])
    html = folder / f"{name}.render.html"
    screenshot = folder / f"{name}.render.png"
    profile = folder / f".edge-profile-{name}"
    profile.mkdir(parents=True, exist_ok=True)
    uri = base64.b64encode(svg).decode("ascii")
    html.write_text(
        '<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" '
        'content="default-src \'none\'; img-src data:; style-src \'unsafe-inline\'">'
        f'<img style="position:absolute;left:0;top:0" width="{width}" height="{height}" '
        f'src="data:image/svg+xml;base64,{uri}">',
        encoding="utf-8",
    )
    screenshot.unlink(missing_ok=True)
    try:
        result, _ = _run_subproc(
            [
                tc_mod.EDGE,
                "--headless=new",
                "--disable-gpu",
                "--disable-background-networking",
                "--disable-crash-reporter",
                "--disable-breakpad",
                "--disable-extensions",
                "--no-first-run",
                "--no-default-browser-check",
                "--force-device-scale-factor=1",
                "--hide-scrollbars",
                f"--user-data-dir={profile}",
                f"--window-size={max(width + 40, 600)},{max(height + 180, 600)}",
                f"--screenshot={screenshot}",
                html.as_uri(),
            ],
            folder,
            screenshot.stem + ".edge",
            env=env,
            timeout=50,
            edge=True,
        )
        if result.returncode or not screenshot.is_file():
            raise ValueError(f"Edge screenshot failed: {tc_mod.diagnostics(result)}")
        with Image.open(screenshot) as image:
            if image.width < width or image.height < height:
                raise ValueError(f"Edge bitmap {image.size} smaller than SVG viewport {width}x{height}")
            raster = image.crop((0, 0, width, height)).convert("RGB")
        if raster.convert("L").getextrema()[0] > 245:
            raise ValueError("SVG renders blank")
        return values, raster
    finally:
        html.unlink(missing_ok=True)
        screenshot.unlink(missing_ok=True)
        shutil.rmtree(profile, ignore_errors=True)


def compute_compile_key(
    *,
    tex_sha256: str,
    dependency_hashes: dict[str, str],
    toolchain_sha256: str,
    trim_policy: str = TRIM_POLICY_VERSION,
) -> str:
    """Per-figure compilation cache key C (independent of group ID, absolute paths, or sibling figures)."""
    return _canon_sha(
        {
            "schema": 1,
            "tex_sha256": tex_sha256,
            "dependency_hashes": dependency_hashes,
            "toolchain_sha256": toolchain_sha256,
            "trim_policy": trim_policy,
        }
    )


def compute_review_key(
    *,
    source_key: str,
    scope: str,
    stem: str,
    content_digest: str,
    answer_html_sha256: str,
    figure_spec: dict[str, Any],
    compile_key: str,
    svg_sha256: str,
    flat_sha256: str,
    proof_png_sha256: str,
    preview_png_sha256: str,
    rules_version: str = APPROVAL_RULES_VERSION,
) -> str:
    """Per-figure visual approval key V (independent of group ID, batch time, or sibling figures)."""
    return _canon_sha(
        {
            "schema": 1,
            "rules_version": rules_version,
            "source_key": source_key,
            "scope": scope,
            "stem": stem,
            "content_digest": content_digest,
            "answer_html_sha256": answer_html_sha256,
            "figure_spec": figure_spec,
            "compile_key": compile_key,
            "svg_sha256": svg_sha256,
            "flat_sha256": flat_sha256,
            "proof_png_sha256": proof_png_sha256,
            "preview_png_sha256": preview_png_sha256,
        }
    )


def _toolchain_fingerprint(tc_mod) -> str:
    parts = []
    for p in (
        tc_mod.TEX_BIN / "xelatex.exe",
        tc_mod.TEX_BIN / "dvisvgm.exe",
        tc_mod.MUTOOL,
        tc_mod.OPTIMIZER,
    ):
        pp = Path(p)
        if pp.is_file():
            st = pp.stat()
            parts.append((pp.name, st.st_size, st.st_mtime_ns))
        else:
            parts.append((pp.name, -1, -1))
    return _canon_sha({"tools": parts, "flattener_sha": digest(PIPE / "tikz_svg_flattener.py")})


def compile_single_tikz_figure(
    *,
    tex_path: Path,
    stem: str,
    figure_spec: dict[str, Any],
    tikz_root: Path,
    tmp_dir: Path,
    renderer: Path | None = None,
    render_preview: bool = True,
) -> dict[str, Any]:
    """Deterministically compile one .tex -> PDF -> dvisvgm SVG -> 1px trim -> SVGO -> flat SVG + 300 dpi proof PNG.

    Thread-safe: passes explicit per-figure subprocess env (zero global os.environ mutation) and
    uses an isolated per-figure Edge --user-data-dir.
    """
    tc = _load_tikz_compiler_module()
    tex_path = Path(tex_path).resolve()
    tex_raw = tex_path.read_text(encoding="utf-8")
    tex_clean = tc.extract_tex(tex_raw)
    tex_sha = hashlib.sha256(tex_clean.encode("utf-8")).hexdigest()
    tc_sha = _toolchain_fingerprint(tc)
    compile_key = compute_compile_key(
        tex_sha256=tex_sha,
        dependency_hashes={},
        toolchain_sha256=tc_sha,
    )

    rendered_svg_path = tikz_root / "rendered" / f"{stem}.svg"
    flat_svg_path = tikz_root / "flat" / f"{stem}.svg"
    proof_png_path = tikz_root / "proof" / f"{stem}.png"
    preview_png_path = tikz_root / "preview" / f"{stem}.png"
    cache_meta_path = tikz_root / "cache" / f"{stem}.json"

    # Reuse per-figure cache strictly when compile_key and ALL output hashes match.
    if cache_meta_path.is_file():
        cached = read(cache_meta_path)
        if (
            cached.get("compile_key") == compile_key
            and rendered_svg_path.is_file()
            and flat_svg_path.is_file()
            and proof_png_path.is_file()
            and digest(rendered_svg_path) == cached.get("svg_sha256")
            and digest(flat_svg_path) == cached.get("flat_sha256")
            and digest(proof_png_path) == cached.get("png_sha256")
            and (not cached.get("preview_png_sha256") or (preview_png_path.is_file() and digest(preview_png_path) == cached.get("preview_png_sha256")))
        ):
            # Re-flatten if figure_spec attributes changed (even if TeX did not).
            re_flat = flatten_tikz_svg(rendered_svg_path.read_text(encoding="utf-8"), figure_spec=figure_spec)
            re_flat_sha = hashlib.sha256(re_flat.encode("utf-8")).hexdigest()
            if re_flat_sha == cached.get("flat_sha256"):
                return {**cached, "cache_hit": True}

    for folder in (rendered_svg_path.parent, flat_svg_path.parent, proof_png_path.parent, preview_png_path.parent, cache_meta_path.parent):
        folder.mkdir(parents=True, exist_ok=True)

    tmp_dir = Path(tmp_dir).resolve()
    tmp_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(dir=tmp_dir) as work_stage:
        stage = Path(work_stage)
        runtime_dir = stage / "runtime"
        sub_env = _build_tikz_subprocess_env(tc, runtime_dir)
        build_dir = stage / "build"
        build_dir.mkdir(parents=True, exist_ok=True)
        (build_dir / "figure.tex").write_text(tex_clean, encoding="utf-8")

        proc, _tex_sec = _run_subproc(
            [
                str(tc.TEX_BIN / "xelatex.exe"),
                "-no-shell-escape",
                "-recorder",
                "-interaction=nonstopmode",
                "-file-line-error",
                "-halt-on-error",
                "-output-directory=.",
                "figure.tex",
            ],
            build_dir,
            "xelatex",
            env=sub_env,
            timeout=90,
        )
        if proc.returncode:
            raise ValueError(f"{stem} XeLaTeX failed:\n{tc.diagnostics(proc, contextual=True)}")

        pdf_path = build_dir / "figure.pdf"
        if not pdf_path.is_file():
            raise ValueError(f"{stem} XeLaTeX did not produce figure.pdf")
        pdf_sha = digest(pdf_path)

        # Single-page, CM fallback, and per-glyph TNR font-leak gate parity with Stage 3.
        info_proc, _ = _run_subproc([str(tc.MUTOOL), "info", "-F", "figure.pdf"], build_dir, "pdfinfo", env=sub_env)
        if info_proc.returncode or not re.search(rb"(?m)^Pages:\s*1\s*$", info_proc.stdout):
            raise ValueError(f"{stem} expected exactly 1 PDF page:\n{tc.diagnostics(info_proc)}")
        pdf_fonts = sorted(set(tc.PDF_FONT_RE.findall(info_proc.stdout.decode("utf-8", "replace"))))
        cm_leaks = [f for f in pdf_fonts if tc.CM_FALLBACK_RE.search(f)]
        if cm_leaks:
            raise ValueError(f"{stem} Computer Modern fallback font detected: {cm_leaks}")
        glyph_leaks = _detect_math_font_glyph_leaks(tc, pdf_path, env=sub_env)
        if glyph_leaks:
            raise ValueError(f"{stem} TNR-bound glyph(s) leaked into CM/LM-Math font: {glyph_leaks}")

        # 300 dpi proof PNG directly from exact compiled PDF via mutool draw.
        proof_tmp = build_dir / "proof_300.png"
        draw_proc, _ = _run_subproc(
            [str(tc.MUTOOL), "draw", "-r", str(PROOF_DPI), "-F", "png", "-o", str(proof_tmp), "figure.pdf", "1"],
            build_dir,
            "mutool_draw",
            env=sub_env,
        )
        if draw_proc.returncode or not proof_tmp.is_file():
            raise ValueError(f"{stem} mutool 300 dpi proof render failed: {tc.diagnostics(draw_proc)}")

        # dvisvgm --pdf --no-fonts --exact-bbox
        dvi_proc, _dvi_sec = _run_subproc(
            [
                str(tc.TEX_BIN / "dvisvgm.exe"),
                "--pdf",
                "--no-fonts",
                "--exact-bbox",
                "--precision=4",
                "-o",
                "dvisvgm.svg",
                "figure.pdf",
            ],
            build_dir,
            "dvisvgm",
            env=sub_env,
        )
        if dvi_proc.returncode:
            raise ValueError(f"{stem} dvisvgm failed:\n{tc.diagnostics(dvi_proc)}")

        raw = tc.normalize_svg(re.sub(rb"^\s*<\?xml [^?]*\?>", b"", (build_dir / "dvisvgm.svg").read_bytes(), count=1))

        # Initial 1px (0.75pt) whitespace trim via PyMuPDF/mutool (skips Edge #1); fallback to Edge #1 if unavailable.
        trimmed_raw, trimmed, fitz_used = _trim_svg_1px_fitz(tc, raw, folder=build_dir, env=sub_env)
        if fitz_used:
            raw = trimmed_raw
            box, raster = _edge_render_svg(tc, raw, build_dir, "raw_trimmed", env=sub_env)
        else:
            box, raster = _edge_render_svg(tc, raw, build_dir, "raw", env=sub_env)
            trimmed_raw, trimmed = tc.trim_svg_viewbox(raw, box, raster)
            if trimmed:
                raw = trimmed_raw
                box, raster = _edge_render_svg(tc, raw, build_dir, "raw_trimmed", env=sub_env)

        selected = raw
        opt_note = "raw_retained"
        if Path(tc.OPTIMIZER).is_file():
            try:
                opt_fn = getattr(tc, "optimize_svg_bytes", None)
                cand_raw: bytes | None = None
                if callable(opt_fn):
                    cand_raw, _ = opt_fn(raw, folder=build_dir, env=sub_env)
                else:
                    opt_proc, _ = _run_subproc(["node", str(tc.OPTIMIZER)], build_dir, "svgo", env=sub_env, data=raw)
                    if opt_proc.returncode == 0:
                        cand_raw = opt_proc.stdout
                if cand_raw is not None:
                    cand = tc.normalize_svg(cand_raw)
                    # Check byte reduction BEFORE launching Edge #3; preserve real Edge pixel-diff guard when smaller.
                    if len(cand) < len(raw):
                        cand_box, cand_raster = _edge_render_svg(tc, cand, build_dir, "optimized", env=sub_env)
                        if cand_box == box and cand_raster.size == raster.size:
                            diff = ImageChops.difference(raster, cand_raster)
                            r_c, g_c, b_c = diff.split()
                            bins = ImageChops.lighter(ImageChops.lighter(r_c, g_c), b_c).histogram()
                            changed = sum(bins[25:]) / (raster.width * raster.height)
                            mean = max(ImageStat.Stat(diff).mean)
                            if changed <= 0.002 and mean <= 0.25:
                                selected = cand
                                opt_note = "app_safe_p4"
                    else:
                        opt_note = "not_smaller"
            except Exception as exc:
                opt_note = f"raw_retained:{exc}"

        metrics = tc.svg_metrics(selected)
        if metrics.get("nonUniform"):
            raise ValueError(f"{stem} SVG contains non-uniform scaling or shear transform")

        rendered_svg_path.write_bytes(selected)
        flat_svg = flatten_tikz_svg(selected.decode("utf-8"), figure_spec=figure_spec)
        flat_svg_path.write_text(flat_svg, encoding="utf-8")

        # Save 300 dpi proof PNG at exact physical pt * 300 / 72 target size (or PDF proof).
        with Image.open(proof_tmp) as im:
            im.convert("RGB").save(proof_png_path, dpi=(PROOF_DPI, PROOF_DPI))

        preview_sha = ""
        if render_preview:
            svg_bin = Path(renderer) if renderer is not None else SVG
            if svg_bin.is_file():
                render([flat_svg_path], preview_png_path.parent, renderer=svg_bin, tmp_dir=tmp_dir)
                if preview_png_path.is_file():
                    preview_sha = digest(preview_png_path)

    rec = {
        "stem": stem,
        "figure_id": stem,
        "compile_key": compile_key,
        "tex_sha256": tex_sha,
        "pdf_sha256": pdf_sha,
        "svg_sha256": digest(rendered_svg_path),
        "flat_sha256": digest(flat_svg_path),
        "png_sha256": digest(proof_png_path),
        "preview_png_sha256": preview_sha,
        "toolchain_sha256": tc_sha,
        "dependencies": {},
        "trim": {"trimmed": trimmed, "policy": TRIM_POLICY_VERSION, "viewBox": [str(x) for x in box]},
        "optimization": opt_note,
        "pdf_fonts": pdf_fonts,
        "dpi": PROOF_DPI,
        "rendered_svg": str(rendered_svg_path.resolve()),
        "flat_svg": str(flat_svg_path.resolve()),
        "proof_png": str(proof_png_path.resolve()),
        "preview_png": str(preview_png_path.resolve()) if preview_sha else "",
        "cache_hit": False,
    }
    write(cache_meta_path, rec)
    return rec


def compile_package_figures(
    *,
    work_dir: Path,
    figure_manifest: list[dict[str, Any]],
    tmp_dir: Path,
    renderer: Path | None = None,
    compiler_fn=None,
    max_workers: int | None = None,
) -> dict[str, Any]:
    """Compile all figures listed in figure_manifest in parallel + batched svg_previews.exe."""
    work_dir = Path(work_dir).resolve()
    tikz_root = work_dir / "tikz"
    if not figure_manifest:
        report = {"status": "pass", "complete": True, "errors": [], "figures": []}
        write(tikz_root / "rendered/compile-report.json", report)
        return {"status": "pass", "missing_tex": [], "records": {}}

    missing_tex: list[dict[str, Any]] = []
    for fig in figure_manifest:
        stem = fig["stem"]
        tex_p = Path(fig.get("tex_source_path") or (tikz_root / "src" / f"{stem}.tex"))
        if not tex_p.is_file():
            missing_tex.append({"figure_id": stem, "stem": stem, "qid": fig["qid"], "expected_tex_path": str(tex_p)})
    if missing_tex:
        return {"status": "wait_tex", "missing_tex": missing_tex, "records": {}}

    use_builtin_compiler = compiler_fn is None
    compile_one = compile_single_tikz_figure if use_builtin_compiler else compiler_fn
    worker_count = (
        max(1, min(int(max_workers), len(figure_manifest)))
        if max_workers is not None
        else max(1, min(DEFAULT_COMPILE_WORKERS, os.cpu_count() or 2, len(figure_manifest)))
    )

    def _compile_task(fig: dict[str, Any]) -> tuple[str, dict[str, Any]]:
        stem = fig["stem"]
        tex_p = Path(fig.get("tex_source_path") or (tikz_root / "src" / f"{stem}.tex"))
        spec = fig["figure_specs"][0]
        if use_builtin_compiler:
            comp = compile_single_tikz_figure(
                tex_path=tex_p,
                stem=stem,
                figure_spec=spec,
                tikz_root=tikz_root,
                tmp_dir=tmp_dir,
                renderer=renderer,
                render_preview=False,
            )
        else:
            comp = compile_one(
                tex_path=tex_p,
                stem=stem,
                figure_spec=spec,
                tikz_root=tikz_root,
                tmp_dir=tmp_dir,
                renderer=renderer,
            )
        return stem, comp

    compiled_by_stem: dict[str, dict[str, Any]] = {}
    errors: list[dict[str, Any]] = []

    if worker_count == 1 or len(figure_manifest) == 1:
        for fig in figure_manifest:
            try:
                stem, comp = _compile_task(fig)
                compiled_by_stem[stem] = comp
            except Exception as exc:
                errors.append({"stem": fig["stem"], "error": str(exc)})
    else:
        with ThreadPoolExecutor(max_workers=worker_count) as pool:
            fut_map = {pool.submit(_compile_task, fig): fig for fig in figure_manifest}
            for fut in as_completed(fut_map):
                fig = fut_map[fut]
                try:
                    stem, comp = fut.result()
                    compiled_by_stem[stem] = comp
                except Exception as exc:
                    errors.append({"stem": fig["stem"], "error": str(exc)})

    # Batch-render all missing/fresh preview PNGs in ONE svg_previews.exe invocation.
    if use_builtin_compiler and compiled_by_stem:
        svg_bin = Path(renderer) if renderer is not None else SVG
        if svg_bin.is_file():
            preview_dir = tikz_root / "preview"
            need_preview_stems: list[str] = []
            need_preview_svgs: list[Path] = []
            for fig in figure_manifest:
                stem = fig["stem"]
                comp = compiled_by_stem.get(stem)
                if not comp:
                    continue
                prev_p = preview_dir / f"{stem}.png"
                if (not comp.get("preview_png_sha256")) or (not prev_p.is_file()):
                    flat_p = Path(comp["flat_svg"])
                    if flat_p.is_file():
                        need_preview_stems.append(stem)
                        need_preview_svgs.append(flat_p)
            if need_preview_svgs:
                render(need_preview_svgs, preview_dir, renderer=svg_bin, tmp_dir=tmp_dir)
                for stem in need_preview_stems:
                    prev_p = preview_dir / f"{stem}.png"
                    if prev_p.is_file():
                        comp = dict(compiled_by_stem[stem])
                        comp["preview_png_sha256"] = digest(prev_p)
                        comp["preview_png"] = str(prev_p.resolve())
                        compiled_by_stem[stem] = comp
                        cache_p = tikz_root / "cache" / f"{stem}.json"
                        if cache_p.is_file():
                            saved_meta = read(cache_p)
                            saved_meta["preview_png_sha256"] = comp["preview_png_sha256"]
                            saved_meta["preview_png"] = comp["preview_png"]
                            write(cache_p, saved_meta)

    records: dict[str, dict[str, Any]] = {}
    for fig in figure_manifest:
        stem = fig["stem"]
        if stem not in compiled_by_stem:
            continue
        comp = compiled_by_stem[stem]
        spec = fig["figure_specs"][0]
        ans_sha = hashlib.sha256(fig["answer_html"].encode("utf-8")).hexdigest()
        review_key = compute_review_key(
            source_key=fig["source_key"],
            scope=fig.get("scope") or spec["scope"],
            stem=stem,
            content_digest=fig["content_digest"],
            answer_html_sha256=ans_sha,
            figure_spec=spec,
            compile_key=comp["compile_key"],
            svg_sha256=comp["svg_sha256"],
            flat_sha256=comp["flat_sha256"],
            proof_png_sha256=comp["png_sha256"],
            preview_png_sha256=comp.get("preview_png_sha256") or "",
        )
        records[stem] = {
            **comp,
            "qid": fig["qid"],
            "source_key": fig["source_key"],
            "scope": fig.get("scope") or spec["scope"],
            "slot": fig.get("slot") or stem,
            "figure_spec": spec,
            "review_key": review_key,
        }

    report = {
        "status": "pass" if not errors else "fail",
        "complete": len(records) == len(figure_manifest) and not errors,
        "errors": errors,
        "figures": [records[fig["stem"]] for fig in figure_manifest if fig["stem"] in records],
    }
    write(tikz_root / "rendered/compile-report.json", report)
    if errors:
        raise ValueError(f"TikZ compilation failed for {len(errors)} figure(s): {errors}")

    # Build optional navigation contact sheet from proof PNGs.
    _write_contact_sheet(tikz_root, [records[fig["stem"]] for fig in figure_manifest])
    return {"status": "pass", "missing_tex": [], "records": records}


def _write_contact_sheet(tikz_root: Path, ordered_records: list[dict[str, Any]]) -> None:
    if not ordered_records:
        return
    png_items = [(r["stem"], Path(r["proof_png"])) for r in ordered_records if r.get("proof_png") and Path(r["proof_png"]).is_file()]
    if not png_items:
        return
    sheet = Image.new("RGB", (1200, 260 * ((len(png_items) + 3) // 4)), "white")
    draw = ImageDraw.Draw(sheet)
    for i, (stem, ppath) in enumerate(png_items):
        with Image.open(ppath) as im:
            pic = im.convert("RGBA")
            pic.thumbnail((290, 228))
            x, y = i % 4 * 300, i // 4 * 260
            sheet.paste(pic, (x + (300 - pic.width) // 2, y + 23), pic)
            draw.text((x + 6, y + 4), stem, fill="black")
    sheet.save(tikz_root / "contact_sheet.png")


def apply_figure_approvals(
    *,
    work_dir: Path,
    run_id: str,
    review_patch: dict[str, Any],
    figure_records: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Merge a partial per-figure approval patch (preserving unaffected figures' valid approvals)."""
    work_dir = Path(work_dir).resolve()
    tikz_root = work_dir / "tikz"
    if review_patch.get("version") != 1:
        raise ValueError(f"Unsupported review patch version: {review_patch.get('version')!r}")
    if review_patch.get("run_id") != run_id:
        raise ValueError(f"Review patch run_id mismatch: {review_patch.get('run_id')!r} != {run_id!r}")
    reviews = review_patch.get("reviews")
    if not isinstance(reviews, list) or not reviews:
        raise ValueError("Review patch must contain a non-empty `reviews` list")

    approvals_path = tikz_root / "approvals.json"
    current = read(approvals_path) if approvals_path.is_file() else {"schema_version": 1, "run_id": run_id, "figures": {}}
    if current.get("run_id") != run_id:
        raise ValueError("Existing approvals.json belongs to a different run_id")

    seen_ids: set[str] = set()
    applied_events: list[dict[str, Any]] = []
    for item in reviews:
        fid = str(item.get("figure_id") or "").strip()
        if fid not in figure_records:
            raise ValueError(f"Review patch references unknown figure_id {fid!r}")
        if fid in seen_ids:
            raise ValueError(f"Duplicate figure_id {fid!r} in review patch")
        seen_ids.add(fid)

        expected_v = figure_records[fid]["review_key"]
        got_v = str(item.get("review_key") or "").strip()
        if got_v != expected_v:
            raise ValueError(
                f"Stale review_key for figure {fid!r}: got {got_v[:16]}..., expected {expected_v[:16]}..."
            )
        decision = str(item.get("decision") or "").strip()
        if decision not in ("approved", "redraw"):
            raise ValueError(f"Invalid review decision {decision!r} for figure {fid!r}")
        reviewer = str(item.get("reviewer") or "").strip()
        if not reviewer:
            raise ValueError(f"Missing reviewer for figure {fid!r}")
        at = str(item.get("at") or time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())).strip()
        notes = str(item.get("notes") or "").strip()
        if decision == "redraw" and not notes:
            raise ValueError(f"Redraw decision for figure {fid!r} requires explicit notes")

        event = {
            "figure_id": fid,
            "review_key": got_v,
            "decision": decision,
            "reviewer": reviewer,
            "at": at,
            "notes": notes,
        }
        current["figures"][fid] = event
        applied_events.append(event)

    log_path = tikz_root / "approvals_log.jsonl"
    log_path.parent.mkdir(parents=True, exist_ok=True)
    with log_path.open("a", encoding="utf-8") as fh:
        for ev in applied_events:
            fh.write(json.dumps(ev, ensure_ascii=False) + "\n")
    write(approvals_path, current)
    return current


def check_figure_approvals(
    *,
    work_dir: Path,
    figure_records: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Check which active figures are approved for their current review_key V vs pending/redraw."""
    work_dir = Path(work_dir).resolve()
    approvals_path = work_dir / "tikz/approvals.json"
    stored = (read(approvals_path).get("figures") or {}) if approvals_path.is_file() else {}

    approved: list[str] = []
    pending: list[dict[str, Any]] = []
    redraw: list[dict[str, Any]] = []

    for fid, rec in sorted(figure_records.items()):
        cur_v = rec["review_key"]
        ev = stored.get(fid)
        if ev and ev.get("review_key") == cur_v:
            if ev.get("decision") == "approved":
                approved.append(fid)
            else:
                redraw.append({"figure_id": fid, "review_key": cur_v, "notes": ev.get("notes", "")})
        else:
            pending.append(
                {
                    "figure_id": fid,
                    "stem": rec["stem"],
                    "qid": rec["qid"],
                    "source_key": rec["source_key"],
                    "review_key": cur_v,
                    "proof_png": rec.get("proof_png", ""),
                    "preview_png": rec.get("preview_png", ""),
                    "reason": "stale_approval" if ev else "unreviewed",
                }
            )

    return {
        "all_approved": len(approved) == len(figure_records) and not pending and not redraw,
        "approved_count": len(approved),
        "total_count": len(figure_records),
        "approved": approved,
        "pending": pending,
        "redraw": redraw,
    }


def embed_approved_package_figures(
    *,
    work_dir: Path,
    answers: list[dict[str, Any]],
    figure_records: dict[str, dict[str, Any]],
    batch_outputs: dict[str, str],
) -> tuple[list[dict[str, Any]], dict[str, list[dict[str, Any]]]]:
    """Verify every figure has current-V approval & matching flat SVG hash, then strictly embed into answers_ready.json."""
    work_dir = Path(work_dir).resolve()
    status = check_figure_approvals(work_dir=work_dir, figure_records=figure_records)
    if not status["all_approved"]:
        raise ValueError(
            f"Cannot embed figures before all visual approvals pass: "
            f"approved={status['approved_count']}/{status['total_count']} "
            f"pending={len(status['pending'])} redraw={len(status['redraw'])}"
        )

    by_qid: dict[int, list[tuple[str, str]]] = {}
    tikz_pngs_by_key: dict[str, list[dict[str, Any]]] = {}

    for fid, rec in figure_records.items():
        flat_p = Path(rec["flat_svg"])
        if not flat_p.is_file() or digest(flat_p) != rec["flat_sha256"]:
            raise ValueError(f"Flat SVG missing or tampered after approval for {fid}")
        proof_p = Path(rec["proof_png"])
        if not proof_p.is_file() or digest(proof_p) != rec["png_sha256"]:
            raise ValueError(f"Proof PNG missing or tampered after approval for {fid}")
        flat_svg = flat_p.read_text(encoding="utf-8")
        # Verify mandatory print attributes survived flattening.
        expected_attrs = resolve_print_attrs(rec["figure_spec"])
        for k, v in expected_attrs.items():
            if f'{k}="{v}"' not in flat_svg:
                raise ValueError(f"Flattened SVG {fid} missing required attribute {k}={v!r}")
        by_qid.setdefault(int(rec["qid"]), []).append((rec["slot"], flat_svg))
        tikz_pngs_by_key.setdefault(rec["source_key"], []).append(
            {
                "figure_id": fid,
                "stem": rec["stem"],
                "scope": rec["scope"],
                "path": str(proof_p.resolve()),
                "sha256": rec["png_sha256"],
                "role": expected_attrs["data-print-role"],
                "complexity": expected_attrs["data-print-complexity"],
            }
        )

    out_answers: list[dict[str, Any]] = []
    for row in answers:
        copied = dict(row)
        qid = int(copied["qid"])
        slots = by_qid.get(qid, [])
        if slots:
            copied["answer_html"] = embed_question_figures(
                copied["answer_html"],
                slots,
                allow_legacy_append=False,
                strict_exact_slots=True,
            )
        if MARK.search(copied["answer_html"]):
            raise ValueError(f"Q{qid} unresolved <!--TIKZ:...--> placeholder remained after embed")
        out_answers.append(copied)

    write(
        work_dir / "answers_ready.json",
        {
            "schema_version": 2,
            "answers": out_answers,
            "batch_outputs": batch_outputs,
            "approved_figures": {fid: rec["review_key"] for fid, rec in sorted(figure_records.items())},
            "tikz_pngs_by_key": tikz_pngs_by_key,
        },
    )
    return out_answers, tikz_pngs_by_key


def main():
    ap = cli()
    ap.add_argument(
        "--allow-legacy-append",
        action="store_true",
        help="Allow appending a single figure when an old wave omitted its <!--TIKZ:...--> placeholder",
    )
    args = ap.parse_args()
    w = resolve_batch_dir(args)
    rows, needed, _ = collect(w)
    folder = w / "tikz"
    assert read(folder / "needed_figures.json") == needed
    answers = {a["qid"]: a for a in rows}
    expected_stems = {f["stem"]: f for f in needed}
    paths: dict[str, Path] = {}
    rendered_by_qid: dict[int, list[tuple[str, str]]] = {}

    for task_file in sorted(folder.glob("g[0-9]*/tasks.json")):
        group = task_file.parent
        tasks = read(task_file)
        rp = group / "rendered/compile-report.json"
        report = read(rp if rp.exists() else group / "compile-report.json")
        assert report["status"] == "pass" and not report["errors"] and report.get("complete", True)
        evidence = {f["stem"]: f for f in report["figures"]}
        assert set(evidence) == {t["stem"] for t in tasks}
        for t in tasks:
            qid = t["qid"]
            stem = t["stem"]
            assert stem in expected_stems and stem not in paths
            html = answers[qid]["answer_html"]
            assert t["answer_html"] == html and t["figure_specs"] == expected_stems[stem]["figure_specs"]
            src = group / "rendered" / (stem + ".svg")
            assert digest(src) == evidence[stem]["svg_sha256"]
            spec = t["figure_specs"][0] if t.get("figure_specs") else None
            flat = flatten_tikz_svg(src.read_text(encoding="utf8"), figure_spec=spec)
            out = folder / "flat" / (stem + ".svg")
            out.parent.mkdir(exist_ok=True)
            out.write_text(flat, encoding="utf8")
            paths[stem] = out
            slot = t.get("slot") or (spec.get("slot") if spec else None) or stem
            rendered_by_qid.setdefault(qid, []).append((slot, flat))

    assert set(paths) == set(expected_stems), f"Missing figures: {sorted(set(expected_stems) - set(paths))}"
    for qid, slots in rendered_by_qid.items():
        answers[qid]["answer_html"] = embed_question_figures(
            answers[qid]["answer_html"],
            slots,
            allow_legacy_append=args.allow_legacy_append,
        )

    pngs = folder / "png"
    render(list(paths.values()), pngs)
    if paths:
        ordered = sorted(paths)
        sheet = Image.new("RGB", (1200, 260 * ((len(ordered) + 3) // 4)), "white")
        draw = ImageDraw.Draw(sheet)
        for i, stem in enumerate(ordered):
            with Image.open(pngs / f"{stem}.png") as im:
                pic = im.convert("RGBA")
                pic.thumbnail((290, 228))
                x, y = i % 4 * 300, i // 4 * 260
                sheet.paste(pic, (x + (300 - pic.width) // 2, y + 23), pic)
                draw.text((x + 6, y + 4), stem, fill="black")
        sheet.save(folder / "contact_sheet.png")
    assert not any(re.search(r"<!--\s*TIKZ\s*:", a["answer_html"], re.I) for a in rows)
    write(w / "answers_ready.json", {"answers": rows, "batch_outputs": output_hashes(w)})


def output_hashes(w):
    return {b["batch_id"]: digest(w / "batches" / b["batch_id"] / "output.json") for b in read(w / "batches/manifest.json")}


if __name__ == "__main__":
    main()
