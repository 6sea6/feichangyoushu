"""Capture the legacy implementation in a new, explicit, isolated directory."""
from __future__ import annotations

import argparse
import base64
import copy
import hashlib
import importlib.metadata
import inspect
import io
import json
import os
import platform
import statistics
import sys
import time
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
FIXED_TIME = "2026-01-01T00:00:00+00:00"


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def bytes_record(raw):
    return {
        "expected_utf8": raw.decode("utf-8"),
        "expected_hex": raw.hex(),
        "expected_base64": base64.b64encode(raw).decode("ascii"),
        "sha256": hashlib.sha256(raw).hexdigest(),
        "byte_length": len(raw),
    }


def capture_digest(exchange, value):
    captured = []
    original_sha = hashlib.sha256

    def capture_sha(raw):
        captured.append(raw)
        return original_sha(raw)

    with patch.object(exchange, "hashlib", SimpleNamespace(sha256=capture_sha)):
        digest = exchange.digest(value)
    if len(captured) != 1 or digest != original_sha(captured[0]).hexdigest():
        raise AssertionError("Unexpected legacy content digest call")
    return captured[0]


def capture_field_hashes(package, value):
    captured = []
    original_sha = package.sha

    def capture_sha(raw):
        captured.append(raw)
        return original_sha(raw)

    with patch.object(package, "sha", capture_sha):
        hashes = package.hashes(value)
    if len(captured) != len(package.FIELDS):
        raise AssertionError("Unexpected legacy field digest call")
    if any(hashes[field] != original_sha(raw) for field, raw in zip(package.FIELDS, captured)):
        raise AssertionError("Unexpected legacy field digest bytes")
    return [{"field": field, "field_present": field in value, **bytes_record(raw)}
            for field, raw in zip(package.FIELDS, captured)]


def json_hash_vectors(course, exchange, package):
    cases = [
        ("null", "null"),
        ("empty-array", "[]"),
        ("missing-object", "{}"),
        ("null-vs-empty-vs-missing", '{"present":null,"empty":[],"object":{}}'),
        ("chinese-math", '{"题干":"若 α²＋β²=π，求 √2 ≤ x ∈ ℝ. 𝑥 😀","章":"几何"}'),
        ("nested-key-order", '{"z":[null,[],{"乙":2,"a":true}],"A":{"β":"值","b":false},"a":0}'),
        ("float-boundaries", '{"negative_zero":-0.0,"integer_zero":-0,"integral_float":1.0,"small":1e-7,"small_threshold":1e-6,"decimal_threshold":1e-4,"exponent_threshold":1e-5,"plain":1e15,"large":1e16,"positive_exp":1e20,"dimension":34.5,"subnormal":5e-324,"largest":1.7976931348623157e308}'),
        ("integer-boundaries", '{"exact":9007199254740993,"signed":9223372036854775807,"unsigned":18446744073709551615,"unbounded":18446744073709551616}'),
        ("escaping", '{"text":"引号\\\"、反斜杠\\\\、斜杠/、换行\\n、回车\\r、制表\\t、控制\\u0000、分隔\\u2028\\u2029、</script>"}'),
        ("unicode-order-and-normalization", '{"𐀀":1,"\\ue000":2,"é":"é","é":"é"}'),
        ("dimensions", '{"print_layout":{"figures":[{"width_mm":34.5,"role":"composite","panel_grid":{"rows":1,"columns":2}}]},"placement":{"width":125.75,"y":91.25,"x":10.5}}'),
    ]
    vectors = []
    for identity, input_json in cases:
        value = json.loads(input_json)
        for algorithm, raw in (("course_canonical", course.canonical(value)),
                               ("content_digest", capture_digest(exchange, value))):
            vectors.append({"id": identity, "algorithm": algorithm, "input_json": input_json,
                            **bytes_record(raw)})
    field_cases = [
        ("missing", {}),
        ("explicit-null", {field: None for field in package.FIELDS}),
        ("empty-values", {"title": "", "number": "", "stem_html": "", "pages": [],
                          "course_layout": [], "print_layout": {}, "knowledge": [],
                          "methods": [], "answer_html": "", "answer_reviewed": False}),
        ("math-dimensions", {"title": "中文 α² √2", "number": "11", "question_type": "解答题",
                             "stem_html": "<p><math><mi>x</mi></math></p>",
                             "pages": [{"id": "p", "html": "<p>条件.</p>"}],
                             "print_layout": {"figures": [{"id": "f", "width_mm": 34.5}]},
                             "classroom_layout": {"figure_height": 360.0},
                             "answer_html": "<p>π</p>", "answer_reviewed": True,
                             "knowledge": ["根式", "几何"], "methods": ["配方法"], "difficulty": 3}),
    ]
    fields = [{"id": identity, "question_json": json.dumps(value, ensure_ascii=False),
               "fields": capture_field_hashes(package, value)} for identity, value in field_cases]
    rejected = []
    for algorithm, callback in (("course_canonical", course.canonical),
                                ("content_digest", lambda value: capture_digest(exchange, value))):
        try:
            callback(json.loads('{"text":"\\ud800"}'))
        except UnicodeEncodeError as error:
            rejected.append({"algorithm": algorithm, "input_json": '{"text":"\\ud800"}',
                             "expected_exception": type(error).__name__})
        else:
            raise AssertionError("Expected legacy unpaired-surrogate rejection")
    serialization_cases = []
    for identity, input_json in cases:
        compact, spaced = [item for item in vectors if item["id"] == identity]
        serialization_cases.append({"name": identity, "value": json.loads(input_json),
                                    "input_json": input_json,
                                    "compact": compact["expected_utf8"], "spaced": spaced["expected_utf8"],
                                    "compact_sha256": compact["sha256"], "spaced_sha256": spaced["sha256"]})
    return {"format": "math-bank-legacy-hash-vectors", "version": 1,
            "serialization_cases": serialization_cases,
            "vectors": vectors, "field_vectors": fields, "rejected_vectors": rejected}


def synthetic_package(course):
    svg = b'<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><path d="M10 70L60 10L110 70Z" fill="none" stroke="black"/></svg>'
    filename = "assets/" + course.sha(svg) + ".svg"
    document = {
        "format": "math-bank-course", "version": 2,
        "course": {"id": "baseline-course", "title": "虚构中文 α 课程", "revision": 1},
        "chapters": [{"id": "chapter", "title": "几何", "lessons": [
            {"id": "lesson", "title": "第1课时", "sections": [
                {"id": "section", "title": "解答题", "question_ids": ["q1"]}]}]}],
        "questions": [{"id": "q1", "title": "虚构根式题", "number": "11", "question_type": "解答题",
                       "knowledge": ["根式"], "methods": [], "difficulty": 3,
                       "answer_html": "<p>√2.</p>", "answer_reviewed": False,
                       "pages": [{"id": "p1", "html": "<p>若 <math><msup><mi>x</mi><mn>2</mn></msup></math> = 2，求正数 x.</p>",
                                  "layout": "bottom", "figures": [{"id": "f1", "asset_id": "a1",
                                      "src": "/" + filename, "alt": "虚构三角形", "label": "图1",
                                      "placement": {"x": 10.5, "y": 91.25, "width": 125.75}}]}],
                       "print_layout": {"figures": [{"id": "f1", "width_mm": 34.5,
                                                        "role": "diagram", "complexity": "simple"}]}}],
        "assets": [{"id": "a1", "file": filename, "approved_revision": 1}], "originals": [],
    }
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w") as archive:
        for name, raw in (("manifest.json", course.canonical(document)), (filename, svg)):
            entry = zipfile.ZipInfo(name, date_time=(2020, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(entry, raw)
    return stream.getvalue()


def capture_protocols(output, main, storage, course, package, exchange):
    raw = synthetic_package(course)
    (output / "synthetic-course.zip").write_bytes(raw)
    with patch.object(storage, "now", lambda: FIXED_TIME):
        preview = package.preview(raw)
        initial = copy.deepcopy(package.PREVIEWS[preview["preview_id"]])
        package.apply(preview["preview_id"], backup=main.backup_archive)
        repeated = package.preview(raw)
        cached = package.PREVIEWS[repeated["preview_id"]]
    stored = storage.get("questions", 1)
    stored["future_metadata"] = {"保留未知字段": [None, -0.0, 1e-7]}
    storage.put("questions", {key: value for key, value in stored.items() if key != "id"}, 1)
    stored = storage.get("questions", 1)
    response = main.content_template("1")
    template = json.loads(response.body)
    filled = copy.deepcopy(template)
    filled["questions"][0]["notes"] = "虚构填写备注 α²"
    with patch.object(storage, "now", lambda: FIXED_TIME):
        visible = exchange.preview(json.dumps(filled, ensure_ascii=False).encode("utf-8"), main.normalized_question)
    proposed = exchange.PREVIEWS[visible["preview_id"]]["proposed"][0]
    if proposed["baseline"] != exchange.digest(stored):
        raise AssertionError("Legacy preview baseline mismatch")
    document, _ = course.read_package(raw)
    result = {
        "format": "math-bank-legacy-protocol-fixtures", "version": 1,
        "package": {
            "archive_sha256": course.sha(raw), "document": document,
            "document_hash": {**bytes_record(course.canonical(document)), "actual_preview_digest": initial["digest"]},
            "incoming_question_hash": {**bytes_record(course.canonical(document["questions"][0])),
                                       "actual_record_digest": initial["incoming"][0]["package_incoming_hash"]},
            "absent_dataset_hash": {**bytes_record(course.canonical(None)), "actual_preview_digest": initial["dataset_baseline"]},
            "existing_dataset": {key: value for key, value in storage.get("datasets", "baseline-course").items() if key != "id"},
            "existing_dataset_baseline": cached["dataset_baseline"],
            "existing_question": cached["changes"][0]["local"],
            "existing_question_baseline": cached["baselines"][1],
            "repeated_import_counts": repeated["counts"],
        },
        "content_template": {
            "stored_question": stored, "actual_response": bytes_record(response.body),
            "filled_document": filled, "proposed_baseline": proposed["baseline"],
            "baseline_bytes": bytes_record(capture_digest(exchange, stored)),
            "proposed_revision": proposed["revision"], "proposed_patch": proposed["patch"],
            "changed_fields": visible["questions"][0]["changed_fields"],
        },
    }
    for part in (result["package"]["document_hash"], result["package"]["incoming_question_hash"], result["package"]["absent_dataset_hash"]):
        actual = part.get("actual_preview_digest", part.get("actual_record_digest"))
        if actual != part["sha256"]:
            raise AssertionError("Legacy package digest mismatch")
    write_json(output / "protocol-fixtures.json", result)
    package.PREVIEWS.clear()
    exchange.PREVIEWS.clear()


def question_record(identity):
    source = (identity - 1) % 2
    chapter = ((identity - 1) // 100) % 10
    lesson = ((identity - 1) // 20) % 5
    section = identity % 4
    body = f"<p>合成数学题 {identity}，求 x² + α = √2. {('已知条件与推导. ' * 12)}</p>"
    return {
        "source_key": f"synthetic:{identity}", "source_question_id": f"q{identity}",
        "title": f"虚构题目 {identity}", "number": str(identity), "group": "合成数学", "chapter": f"章{chapter}",
        "lesson": f"课时{lesson}", "question_type": ("选择题", "填空题", "解答题", "综合题")[section],
        "stem_html": body, "plain_text": f"合成数学题 {identity} 求 x² α √2 {('条件 推导 ' * 12)}",
        "pages": [{"id": f"p{identity}", "html": body}], "knowledge": ["根式", f"标签{identity % 10}"],
        "methods": [f"方法{identity % 3}"], "difficulty": identity % 5 + 1, "notes": "",
        "answer_html": "", "answer_reviewed": False, "reviewed": False, "latex": "", "revision": 1,
        "created_at": FIXED_TIME, "catalog_source": {"id": f"source{source}", "title": ("原有练习", "补充练习")[source]},
        "catalog_path": [{"id": "synthetic", "title": "合成数学", "kind": "course"},
                         {"id": f"ch{chapter}", "title": f"章{chapter}", "kind": "chapter"},
                         {"id": f"ch{chapter}-le{lesson}", "title": f"课时{lesson}", "kind": "lesson"},
                         {"id": f"s{section}", "title": f"栏目{section}", "kind": "section"}],
    }


def seed_questions(storage, count):
    with storage.connect() as connection:
        for table in ("mistakes", "snapshots", "baskets", "questions", "datasets", "jobs", "settings"):
            connection.execute("DELETE FROM " + table)
        connection.executemany("INSERT INTO questions(id,source_key,payload) VALUES (?,?,?)",
            ((identity, f"synthetic:{identity}", json.dumps(question_record(identity), ensure_ascii=False))
             for identity in range(1, count + 1)))
    return storage.DB.stat().st_size


def response_summary(result):
    if "items" in result:
        return {"total": result["total"], "page": result["page"], "page_size": result["page_size"],
                "ids": [item["id"] for item in result["items"]]}

    def count_nodes(nodes):
        return sum(1 + count_nodes(node.get("children", [])) for node in nodes)

    return {"source_roots": len(result["sources"]), "catalog_nodes": count_nodes(result["sources"]),
            "uncatalogued_count": result["uncatalogued_count"]}


def measure_queries(output, storage, main, repeats):
    raw_results = []
    summaries = []
    for count in (1000, 10000):
        database_bytes = seed_questions(storage, count)
        operations = [
            ("first_page", lambda: main.questions()),
            ("next_page", lambda: main.questions(page=2)),
            ("filter_exact_tags", lambda: main.questions(knowledge="标签3", method="方法1", difficulty=4)),
            ("search_casefold_and", lambda: main.questions(q="α X²")),
            ("identity_shortcut", lambda: main.questions(q=f"No. {count // 2}")),
            ("catalog", main.source_catalog),
        ]
        for name, callback in operations:
            payload_counts = []
            original_loads = json.loads

            def counting_loads(value, *args, **kwargs):
                payload_counts.append(len(value))
                return original_loads(value, *args, **kwargs)

            with patch.object(json, "loads", counting_loads):
                expected = response_summary(callback())
            samples = []
            for repetition in range(repeats):
                started = time.perf_counter_ns()
                result = callback()
                elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
                if response_summary(result) != expected:
                    raise AssertionError("Unstable synthetic query result: " + name)
                samples.append(elapsed_ms)
                raw_results.append({"question_count": count, "operation": name, "repetition": repetition + 1,
                                    "elapsed_ms": elapsed_ms, "result": expected})
            summaries.append({"question_count": count, "operation": name, "median_ms": statistics.median(samples),
                              "samples_ms": samples, "json_load_calls_in_separate_probe": len(payload_counts),
                              "json_input_characters_in_separate_probe": sum(payload_counts),
                              "database_bytes": database_bytes, "result": expected})
    write_json(output / "query-performance.json", {
        "format": "math-bank-legacy-query-baseline", "version": 1, "repeats": repeats,
        "timing_scope": "Direct calls to existing FastAPI endpoint functions; no HTTP transport or browser rendering.",
        "cache_state": "One untimed instrumented probe before measured samples; warm OS and SQLite caches.",
        "instrumentation": "JSON decode counts are collected separately and are excluded from timings.",
        "summary": summaries, "raw_records": raw_results,
    })
    return summaries


def api_inventory(main):
    routes = []
    for route in main.app.routes:
        if not getattr(route, "path", "").startswith("/api/"):
            continue
        source = inspect.getsourcefile(route.endpoint)
        _, line = inspect.getsourcelines(route.endpoint)
        routes.append({"path": route.path, "methods": sorted(route.methods),
                       "handler": route.endpoint.__name__, "source": Path(source).relative_to(ROOT).as_posix(),
                       "line": line, "signature": str(inspect.signature(route.endpoint))})
    paths = {route["path"] for route in routes}
    if "/api/import" in paths or "/api/source/preview" in paths:
        raise AssertionError("Recheck closed HTML import endpoints")
    return {"format": "math-bank-legacy-api-inventory", "version": 1, "routes": routes,
            "static_mounts": [{"path": route.path, "name": route.name} for route in main.app.routes
                              if type(route).__name__ == "Mount"],
            "maker_cli": {"module": "backend.course_package", "commands": ["build", "validate", "import", "preview"]},
            "closed_direct_html_import": "No creation endpoint; existing import_html/source_preview job inspection and retry remain."}


def environment(main):
    packages = {}
    for package in ("fastapi", "starlette", "pydantic", "Pillow", "latex2mathml", "python-docx", "playwright", "PyMuPDF"):
        try:
            packages[package] = importlib.metadata.version(package)
        except importlib.metadata.PackageNotFoundError:
            packages[package] = None
    source_files = ("backend/main.py", "backend/storage.py", "backend/course_package.py", "backend/package_import.py",
                    "backend/content_exchange.py", "backend/catalog_structure.py", "backend/question_types.py",
                    "README.md", "数据包协议.md", "打印图片规则.md", "AGENTS.md")
    return {"captured_at": datetime.now(timezone.utc).isoformat(), "source_revision": main.LOADED_SOURCE_REVISION,
            "python": sys.version, "python_executable": sys.executable, "platform": platform.platform(),
            "machine": platform.machine(), "processor": platform.processor(), "logical_cpus": os.cpu_count(),
            "sqlite_version": main.sqlite3.sqlite_version, "packages": packages,
            "source_files_sha256": {name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in source_files}}


def report(output, info, summaries, route_count):
    lines = ["# 旧实现阶段 0 基线", "", f"程序指纹：`{info['source_revision']}`。", "",
        "本次只使用新建独立工作区及虚构数据，直接调用旧函数；没有启动 HTTP 服务，没有打开正式 data 或外部原课件。",
        "`python-json-hashes.json` 来自实际旧哈希函数；`protocol-fixtures.json` 另覆盖真实课程 ZIP 预览、确认导入、重复预览及填写模板响应和预览基线。",
        "课程首次导入确实调用旧 SQLite Backup API 入口创建独立工作区备份。", "",
        "| 合成题数 | 行为 | 中位数 ms | 独立探针 JSON 解码次数 |", "| --- | --- | ---: | ---: |"]
    for item in summaries:
        lines.append(f"| {item['question_count']} | {item['operation']} | {item['median_ms']:.3f} | {item['json_load_calls_in_separate_probe']} |")
    lines += ["", f"登记 {route_count} 个 API 路由；完整签名及源码位置见 `api-inventory.json`。", "",
        "计时为一次无计时预热后 3–5 次直接函数调用，包含 SQLite 读取、Python JSON 解析、筛选和响应结构构造；不包含 HTTP、React、浏览器排版。",
        "使用所有原始记录及中位数，不宣称 P95。JSON 解码探针与计时分开。目录样本有两个来源、同名栏目和稳定原题号。", "",
        "## 已证实差异与后续约束", "",
        "- 课程摘要、来源摘要、全记录基线及字段基线：按 Unicode 码点排序键、保留 Unicode、紧凑冒号和逗号，SHA256 输入为 UTF-8。",
        "- 填写预览基线：按键排序、保留 Unicode，但保留 Python 默认冒号及逗号后空格；哈希整个当前题目（含 id、revision 和未知字段），不是导出模板条目。模板自身没有额外校验摘要。",
        "- 单字段基线通过 get 取值：缺失与 null 相同；空数组、空对象、空字符串、false 仍有不同摘要。完整对象摘要区分缺失与 null。",
        "- 保留整数与浮点数类型区别、-0.0、指数正号及至少两位指数、Unicode 不归一化；超出 u64 的 Python 整数也存在固定向量，不能无声截断。",
        "- 非配对 UTF-16 代理字符在实际 UTF-8 编码时报 UnicodeEncodeError。协议允许性与序列化兼容性分别验收。",
        "- 旧列表每次读取并解析全库题目再过滤分页；题号快捷查询也如此。JSON 解码次数由单独探针实测，后续 Rust 正常列表必须仅解析当前页正文。",
        "- 旧任务成功状态为 completed，目标架构要求 succeeded；旧编辑仅在传 expected_revision 时检查，目标服务层须保证编辑携带此字段。",
        "- 旧课程 ZIP 输入入口为 512 MiB，read_package 另按 ZIP 元数据检查 2 GiB 展开上限；尚无实际累计字节的流式限制，Rust 必须按目标约束补齐。",
        "", "## 未验证边界", "",
        "本工具不证明冷/热桌面启动、进程总内存、导出耗时及峰值、Word/WPS 原生编辑、实际 PDF/HTML 排版、干净断网安装或触控设备通过。代表导出及这些验证由对应阶段单独执行。",
        "合成数据没有批准的真实题图、原 PDF 或个人真实记录；生成三角 SVG 仅供协议 fixture，不代表图像兼容性验收。", ""]
    (output / "基线报告.md").write_text("\n".join(lines), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="New directory; never reuse an existing workspace")
    parser.add_argument("--repeats", type=int, choices=(3, 4, 5), default=3)
    args = parser.parse_args()
    output = args.output.resolve()
    protected = [(ROOT / name).resolve() for name in ("data", "backend", "frontend", "crates", ".venv", "content")]
    if any(output == location or output.is_relative_to(location) for location in protected):
        parser.error("Output must not be inside a protected data, content, or source directory")
    if output.exists():
        parser.error("Output already exists; select a new directory to protect previous results")
    if any(name == "backend" or name.startswith("backend.") for name in sys.modules):
        parser.error("Run as a fresh process: backend modules must not be imported before isolation")
    output.mkdir(parents=True)
    workspace = output / "workspace"
    os.environ["MATH_BANK_DATA_DIR"] = str(workspace)
    sys.path.insert(0, str(ROOT))
    from backend import content_exchange, course_package, main as legacy, package_import, storage
    if storage.DATA != workspace.resolve() or storage.DB != workspace.resolve() / "bank.sqlite3":
        raise RuntimeError("Legacy storage isolation failed")
    try:
        info = environment(legacy)
        info.update(workspace=str(workspace), output=str(output), formal_data_opened=False,
                    http_server_started=False, repeats=args.repeats)
        write_json(output / "environment.json", info)
        write_json(output / "python-json-hashes.json", json_hash_vectors(course_package, content_exchange, package_import))
        capture_protocols(output, legacy, storage, course_package, package_import, content_exchange)
        inventory = api_inventory(legacy)
        write_json(output / "api-inventory.json", inventory)
        summaries = measure_queries(output, storage, legacy, args.repeats)
        report(output, info, summaries, len(inventory["routes"]))
        artifacts = {path.name: {"bytes": path.stat().st_size, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
                     for path in output.iterdir() if path.is_file()}
        write_json(output / "artifacts.json", artifacts)
        print(json.dumps({"output": str(output), "source_revision": info["source_revision"],
                          "api_routes": len(inventory["routes"]), "performance_cases": len(summaries),
                          "raw_samples": len(summaries) * args.repeats}, ensure_ascii=False))
    finally:
        legacy.pool.shutdown(wait=True, cancel_futures=True)


if __name__ == "__main__":
    main()
