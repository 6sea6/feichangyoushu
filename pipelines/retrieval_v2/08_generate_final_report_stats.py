"""Generate deterministic final-report tables from read-only V2 snapshots."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

import os

PIPE = Path(__file__).resolve().parent
PROJECT = PIPE.parents[1]
ROOT = Path(os.environ.get("RETRIEVAL_V2_ROOT") or (PROJECT / "qa/v2_full_2160")).resolve()
WORK = ROOT / "work"
MERGED = ROOT / "merged"
FORMAL_DB = PROJECT / "dev-runtime/test-data/workspace/bank.sqlite3"
TIERS = ("equivalent", "variant", "related", "reject")
WAVES = ("w1_ch15_ch17", "w2_ch20_ch21", "w3_ch14", "w4_weekend",
         "w5_ch16", "w6_ch18", "w7_ch19")
WAVE_LABELS = ("Baseline", *(f"W{i}" for i in range(1, 8)))
EDGE_FIELDS = ("source_key", "source_scope", "target_key", "target_scope")
SVG = re.compile(r"<svg\b", re.I)
CHAPTER = re.compile(r"^pep:\w+:(?:ch)?(\d{1,2})(?:[.:]|$)")
LINT_ERRORS = ("self_loop", "duplicate_key", "missing_profile", "invalid_source_scope",
               "invalid_target_scope", "default_edge_needs_review", "cross_domain_default", "concept_firewall")
LINT_WARNINGS = ("cross_grade_8a_to_8b_default", "ch16_ch17_reverse_default",
                 "asymmetric_multipart_whole_default", "reason_len", "weak_diff_zh",
                 "mutual_mismatch", "prior_reverse_tier_diff")
DEFECT_RULES = (
    ("知识卡或无作答任务", r"知识卡|无作答任务|没有待填|无设问|漏挖空|非习题"),
    ("题型元数据误标", r"题型.{0,8}(?:误标|错标)|元数据误标"),
    ("分问或校验解析异常", r"作用域(?:误|异常)|自动(?:提取|识别|切分).{0,10}(?:误|异常)|校验.{0,6}误报|数值解析"),
    ("印刷、OCR 或排版错漏", r"OCR|转录|错印|印刷|排版|粘连|错位|脱落"),
    ("文字与图示矛盾或图示条件缺标", r"(?:图文|文字与图|题面与图).{0,12}(?:矛盾|不一致|冲突)|图(?:示|上).{0,12}(?:缺标|未标)"),
    ("定量过约束或不可实现", r"过约束|不可实现|不可能|数值矛盾|不相容"),
    ("条件缺失、歧义或多解", r"条件.{0,8}(?:缺|不全|歧义)|歧义|多解|不唯一|未说明|未给出"),
    ("解答需补证、纠错或独立核定", r"解析|解答|答案|补证|未核"),
)


def read_json(path: Path, fingerprints: dict):
    raw = path.read_bytes()
    fingerprints[path.relative_to(PROJECT).as_posix()] = hashlib.sha256(raw).hexdigest()
    return json.loads(raw)


def stable_formal_db() -> dict:
    def identity():
        st = FORMAL_DB.stat()
        return {
            "size_bytes": st.st_size,
            "mtime_ns": st.st_mtime_ns,
            "wal_exists": FORMAL_DB.with_name(FORMAL_DB.name + "-wal").exists(),
            "shm_exists": FORMAL_DB.with_name(FORMAL_DB.name + "-shm").exists(),
        }
    first = identity()
    with FORMAL_DB.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest()
    if identity() != first:
        raise ValueError("Formal database identity changed while hashing")
    return {"path": str(FORMAL_DB), **first, "sha256": sha,
            "mtime_utc": datetime.fromtimestamp(first["mtime_ns"] // 10**9, timezone.utc)
            .strftime("%Y-%m-%dT%H:%M:%S") + f".{first['mtime_ns'] % 10**9:09d}Z"}


def actual_lint(edges, profiles, fingerprints):
    path = ROOT / "pipeline/lint_edges.py"
    raw = path.read_bytes()
    fingerprints[path.relative_to(PROJECT).as_posix()] = hashlib.sha256(raw).hexdigest()
    source = raw.decode("utf-8-sig")
    # common initializes a work directory at import; lint_entries needs none of its exports.
    source, removed = re.subn(r"^from common import \*\s*$", "", source, flags=re.M)
    if removed != 1:
        raise ValueError("Unexpected lint_edges.py import contract")
    ns = {"__name__": "final_stats_lint"}
    exec(compile(source, str(path), "exec"), ns)
    return ns["lint_entries"](edges, profiles)


def first_node_chapter(profile):
    nodes = profile["curriculum_nodes"]
    if not nodes:
        return "未挂教材节点"
    match = CHAPTER.match(nodes[0])
    return f"第{match[1]}章" if match else "篇章级或其他节点"


def ratio(n, d):
    return n / d if d else None


def profile_counts(rows, tikz):
    statuses = Counter(p["status"] for p in rows)
    domains = Counter(p["domain"] for p in rows)
    return {"questions": len(rows), "usable": statuses["usable"], "needs_review": statuses["needs_review"],
            "usable_rate": ratio(statuses["usable"], len(rows)), "geometry": domains["geometry"],
            "algebra": domains["algebra"], "statuses": dict(statuses), "domains": dict(domains),
            "parts": sum(len(p["parts"]) for p in rows), "tikz": tikz}


def model_stats(profiles, models):
    ids = {m["id"] for m in models}
    if len(models) != 63 or len(ids) != len(models):
        raise ValueError("Expected 63 distinct V2 models in the Rust registry seed")
    main, secondary = Counter(), Counter()
    for p in profiles:
        for part in p["parts"]:
            if part.get("model_id"):
                main[part["model_id"]] += 1
            secondary.update(part.get("secondary_models") or [])
    unknown = (main.keys() | secondary.keys()) - ids
    if unknown:
        raise ValueError(f"Unregistered V2 models: {sorted(unknown)}")
    rows = [{"id": m["id"], "name": m["label_zh"], "main": main[m["id"]],
             "secondary": secondary[m["id"]], "total": main[m["id"]] + secondary[m["id"]]}
            for m in sorted(models, key=lambda v: v["id"])]
    return {
        "registered": len(rows), "main_hits": sum(main.values()), "secondary_hits": sum(secondary.values()),
        "main_covered": len(main), "secondary_covered": len(secondary), "covered": len(main.keys() | secondary.keys()),
        "top15": {k: sorted((r for r in rows if r[k]), key=lambda r: (-r[k], r["id"]))[:15]
                  for k in ("main", "secondary", "total")},
        "zero": [r for r in rows if r["total"] == 0],
        "low_frequency": [r for r in rows if 0 < r["total"] <= 2],
        "all": rows,
    }


def curriculum_stats(profiles):
    def prefix(n):
        if n.startswith(("pep:8a:", "pep:8b:")):
            return n.split(":")[1]
        return "other"
    counts = Counter()
    prefix_hits = defaultdict(Counter)
    question_counts = Counter()
    for p in profiles:
        nodes = p["curriculum_nodes"]
        seen = {prefix(n) for n in nodes}
        for n in nodes:
            prefix_hits[prefix(n)][n] += 1
        question_counts.update(seen)
        volume = seen & {"8a", "8b"}
        counts["+ ".join(sorted(volume)) if volume else "other_only" if nodes else "none"] += 1
    return {
        "prefixes": {k: {"distinct_nodes": len(prefix_hits[k]), "attachments": sum(prefix_hits[k].values()),
                         "questions": question_counts[k], "node_counts": dict(sorted(prefix_hits[k].items()))}
                     for k in ("8a", "8b", "other")},
        "exclusive_groups": {k: counts[k] for k in ("8a", "8b", "8a+ 8b", "other_only", "none")},
    }


def review_stats(profiles, membership):
    rows = []
    by_type = defaultdict(Counter)
    for p in profiles:
        if p["status"] != "needs_review":
            continue
        reasons = p.get("reasons") or []
        joined = " ".join(reasons)
        category = next((label for label, expr in DEFECT_RULES if re.search(expr, joined, re.I)),
                        "其他待人工归类" if reasons else "未填写理由")
        key = p["source_key"]
        label = membership[key]
        by_type[category][label] += 1
        rows.append({"source_key": key, "wave": label, "category": category, "reasons": reasons})
    return {"total": len(rows), "by_category": {
        k: {"total": sum(v.values()), **{label: v[label] for label in WAVE_LABELS}} for k, v in sorted(by_type.items())
    }, "details": rows}


def edge_stats(edges, profiles, membership, fingerprints):
    lint = actual_lint(edges, profiles, fingerprints)
    tier_counts = {k: lint["tiers"].get(k, 0) for k in TIERS}
    if sum(tier_counts.values()) != len(edges):
        raise ValueError(f"Unknown tiers: {sorted(lint['tiers'].keys() - tier_counts.keys())}")
    rows = defaultdict(list)
    endpoint_matrix = Counter()
    cross = cross_default = 0
    by_key = defaultdict(list)
    for e in edges:
        source, target = membership.get(e["source_key"], "未知"), membership.get(e["target_key"], "未知")
        rows[source].append(e)
        endpoint_matrix[source, target] += 1
        cross += source != target and "未知" not in (source, target)
        cross_default += source != target and "未知" not in (source, target) and e["tier"] in TIERS[:2]
        by_key[tuple(e[k] for k in EDGE_FIELDS)].append(e)
    all_sources = len({e["source_key"] for e in edges})
    default = sum(tier_counts[k] for k in TIERS[:2])
    by_wave = {}
    for wave in (*WAVE_LABELS, "未知"):
        members = rows[wave]
        source_count = sum(v == wave for v in membership.values())
        counts = Counter(e["tier"] for e in members)
        cross_rows = [e for e in members if wave != "未知" and membership.get(e["target_key"]) not in (None, wave)]
        wd = sum(counts[k] for k in TIERS[:2])
        by_wave[wave] = {"edges": len(members), "tiers": {k: counts[k] for k in TIERS}, "default_edges": wd,
                         "questions": source_count, "active_sources": len({e["source_key"] for e in members}),
                         "default_per_question": ratio(wd, source_count), "cross_wave_edges": len(cross_rows),
                         "cross_wave_default_edges": sum(e["tier"] in TIERS[:2] for e in cross_rows)}
    pair_counts = Counter()
    same_tier = same_copy = high = 0
    for k, forward in sorted(by_key.items()):
        rk = k[2:] + k[:2]
        if k >= rk or rk not in by_key or len(forward) != 1 or len(by_key[rk]) != 1:
            continue
        f, r = forward[0], by_key[rk][0]
        pair_counts[" / ".join(sorted((f["tier"], r["tier"])))] += 1
        same_tier += f["tier"] == r["tier"]
        same_copy += f["reason_zh"] == r["reason_zh"]
        high += (f["tier"] in TIERS[:2] and r["tier"] == "reject"
                 or r["tier"] in TIERS[:2] and f["tier"] == "reject")
    mutual = sum(pair_counts.values())
    return {
        "total": len(edges), "tiers": tier_counts, "default_edges": default,
        "active_sources": all_sources, "default_per_question": ratio(default, len(profiles)),
        "default_per_active_source": ratio(default, all_sources),
        "cross_wave_edges": cross, "cross_wave_default_edges": cross_default,
        "endpoint_matrix": [{"source_wave": a, "target_wave": b, "edges": n}
                            for (a, b), n in sorted(endpoint_matrix.items())],
        "by_wave": by_wave, "lint_errors": lint["error_count"], "lint_warnings": lint["warning_count"],
        "lint_error_types": {k: lint["error_types"].get(k, 0) for k in dict.fromkeys((*LINT_ERRORS, *lint["error_types"]))},
        "lint_warning_types": {k: lint["warning_types"].get(k, 0) for k in dict.fromkeys((*LINT_WARNINGS, *lint["warning_types"]))},
        "lint_question_level_mutual_pairs": lint["mutual_pairs"],
        "exact_reverse": {"pairs": mutual, "same_tier": same_tier, "different_tier": mutual - same_tier,
                          "same_reason": same_copy, "default_vs_reject": high,
                          "edges_outside_unique_reverse_pairs": len(edges) - 2 * mutual,
                          "tier_combinations": dict(sorted(pair_counts.items()))},
    }

def snapshot(strict, fingerprints):
    profiles = read_json(MERGED / "v2_merged_sidecar.json", fingerprints)["entries"]
    edges = read_json(MERGED / "v2_merged_edges.json", fingerprints)["entries"]
    by_key = {p["source_key"]: p for p in profiles}
    if len(by_key) != len(profiles):
        raise ValueError("Merged sidecar has duplicate source_key")
    global_commits = {}
    for location in (WORK / "global_commit.json", ROOT / "global_backfill/global_commit.json"):
        if location.is_file():
            global_commits[location.relative_to(PROJECT).as_posix()] = read_json(location, fingerprints)
    if strict and (len(profiles) != 2160 or not global_commits):
        raise ValueError("--strict-2160 requires 2,160 merged profiles and an S7 global_commit.json")

    membership, chapters, selected_counts, records = {}, {}, {}, {}
    for label, directory in zip(WAVE_LABELS[1:], WAVES):
        folder = ROOT / "waves" / directory
        selected = folder / "selected.json"
        selected_counts[label] = None
        if selected.is_file():
            items = read_json(selected, fingerprints)
            selected_counts[label] = len(items)
            for q in items:
                key = q["source_key"]
                if key in membership:
                    raise ValueError(f"Duplicate wave selection for {key}")
                membership[key] = label
                chapters[key] = q["chapter"]
        commits = [p for p in (folder / "commit.json", folder / "audit/commit.json") if p.is_file()]
        docs = [folder / "audit" / p for p in (
            "audit_answers_tikz.md", "audit_classify_edges.md", "audit_web_carbon.md",
            "structural_preflight.json", "web_carbon_blind_audit.json", "closure_patch.json")]
        records[label] = {"commits": {p.relative_to(PROJECT).as_posix(): read_json(p, fingerprints) for p in commits},
                          "audit_files": [p.relative_to(PROJECT).as_posix() for p in docs if p.is_file()]}

    baseline = MERGED / "baseline_492_sidecar.json"
    known_baseline = None
    if baseline.is_file():
        baseline_rows = read_json(baseline, fingerprints)["entries"]
        known_baseline = {p["source_key"] for p in baseline_rows}
        if len(known_baseline) != len(baseline_rows) or not known_baseline <= by_key.keys():
            raise ValueError("Baseline source_key coverage differs from merged profiles")
        if known_baseline & membership.keys():
            raise ValueError("Baseline overlaps a wave selection")
        if by_key.keys() - membership.keys() != known_baseline:
            raise ValueError("Merged profiles do not map to baseline or a selected wave")
    members = {k: membership.get(k, "Baseline") for k in by_key}
    buckets = defaultdict(list)
    chapter_rows = defaultdict(list)
    w4_nodes = defaultdict(list)
    figures = {}
    for p in sorted(profiles, key=lambda r: r["source_key"]):
        key = p["source_key"]
        label = members[key]
        chapter = chapters.get(key) or first_node_chapter(p)
        buckets[label].append(p)
        chapter_rows[label, chapter].append(p)
        if label == "W4":
            w4_nodes[first_node_chapter(p)].append(p)
        if label != "Baseline":
            figures[key] = len(SVG.findall((p.get("solution_draft") or {}).get("html") or ""))
    def counts(rows, historical=False):
        return profile_counts(rows, None if historical else sum(figures.get(r["source_key"], 0) for r in rows))
    questions = {label: {**counts(buckets[label], label == "Baseline"),
                         "selected": len(known_baseline) if label == "Baseline" and known_baseline is not None
                         else selected_counts.get(label)}
                 for label in WAVE_LABELS}
    chapters = [{"wave": label, "chapter": chapter, **counts(rows, label == "Baseline")}
                for (label, chapter), rows in sorted(chapter_rows.items())]
    edges_report = edge_stats(edges, by_key, members, fingerprints)
    checks = []
    cumulative_questions = questions["Baseline"]["questions"]
    cumulative_edges = edges_report["by_wave"]["Baseline"]["edges"]
    for label in WAVE_LABELS[1:]:
        row = questions[label]
        cumulative_questions += row["questions"]
        cumulative_edges += edges_report["by_wave"][label]["edges"]
        if row["selected"] is not None and row["questions"] not in (0, row["selected"]):
            checks.append(f"{label}: merged question count differs from selected count")
        for name, commit in records[label]["commits"].items():
            if commit.get("profiles") is not None and commit["profiles"] != cumulative_questions:
                checks.append(f"{name}: cumulative profile count differs")
            if not global_commits and commit.get("edges") is not None and commit["edges"] != cumulative_edges:
                checks.append(f"{name}: cumulative edge count differs")
    for name, commit in global_commits.items():
        for key, actual in (("profiles", len(profiles)), ("total_edges", len(edges)), ("tiers", edges_report["tiers"]),
                            ("lint_errors", edges_report["lint_errors"])):
            if key in commit:
                claimed = {t: commit[key].get(t, 0) for t in TIERS} if key == "tiers" else commit[key]
                if claimed != actual:
                    checks.append(f"{name}: {key} differs from merged snapshot")
        if {"prior_edges", "backfill_edges"} <= commit.keys() and commit["prior_edges"] + commit["backfill_edges"] != len(edges):
            checks.append(f"{name}: prior_edges + backfill_edges differs from total")
    if strict and checks:
        raise ValueError("Strict cross-check failed: " + "; ".join(checks))

    models = read_json(PROJECT / "content/retrieval.models.seed.json", fingerprints)["models"]
    return {
        "questions": counts(profiles), "questions_by_wave": questions, "questions_by_chapter": chapters,
        "w4_by_first_curriculum_chapter": [{"chapter": k, **counts(rows)} for k, rows in sorted(w4_nodes.items())],
        "models": model_stats(profiles, models), "curriculum": curriculum_stats(profiles),
        "edges": edges_report, "needs_review": review_stats(profiles, members),
        "wave_evidence": records, "global_commits": global_commits, "cross_check_findings": checks,
        "input_sha256": fingerprints,
    }


def markdown(data):
    def text(s):
        return str(s).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("|", r"\|").replace("\n", " ")
    def fmt(val, percent=False):
        if val is None:
            return "N/A"
        if percent:
            return f"{val:.2%}"
        return f"{val:.2f}" if isinstance(val, float) else val
    lines = ["# 全题库2160题 V2 升级验收统计表", "",
             f"本表覆盖合并快照中的 **{data['questions']['questions']:,} 题 / {data['edges']['total']:,} 条有向边**。",
             "选题清单用于归属波次，分类预览不计入合并统计。", ""]
    def section(title):
        lines.extend([f"## {title}", ""])
    def table(headers, rows):
        lines.extend(["| " + " | ".join(headers) + " |", "| " + " | ".join(["---"] * len(headers)) + " |"])
        for values in rows:
            lines.append("| " + " | ".join(text(v) for v in values) + " |")
        lines.append("")
    qkeys = ("questions", "usable", "needs_review", "usable_rate", "geometry", "algebra", "parts", "tikz")
    def qcells(r):
        return [fmt(r[k], k == "usable_rate") for k in qkeys]
    qlabels = ("题数", "usable", "needs_review", "可用率", "几何", "代数", "parts", "新增 TikZ")
    section("一、题量与可用性")
    table(("波次", "选题数", *qlabels),
          [(k, fmt(v["selected"]), *qcells(v)) for k, v in data["questions_by_wave"].items()]
          + [("合并总计", "—", *qcells(data["questions"]))])
    table(("波次", "来源章节", *qlabels),
          [(r["wave"], r["chapter"], *qcells(r)) for r in data["questions_by_chapter"]])
    if data["w4_by_first_curriculum_chapter"]:
        table(("W4 首节点章节", *qlabels),
              [(r["chapter"], *qcells(r)) for r in data["w4_by_first_curriculum_chapter"]])
    lines.extend(["新增 TikZ 按非 Baseline 最终答案内嵌 SVG 计数。Baseline 沿用历史口径，首次挂载的教材节点用于归章。", ""])

    models = data["models"]
    section("二、V2 模型覆盖")
    lines.extend([f"主模型 {models['main_hits']} 次，覆盖 {models['main_covered']} 个。副模型 {models['secondary_hits']} 次，"
                  f"覆盖 {models['secondary_covered']} 个。主副合计覆盖 {models['covered']}/{models['registered']} 个。", ""])
    for label, rows in [(f"Top 15 · {v}", models["top15"][k]) for k, v in
                        (("main", "主模型"), ("secondary", "副模型"), ("total", "合计"))] + [
                        ("零命中", models["zero"]), ("低频（1–2 次）", models["low_frequency"]),
                        ("全部模型", models["all"])]:
        lines.extend([f"### {label}", ""])
        table(("模型 ID", "模型名", "主", "副", "合计"),
              [(r["id"], r["name"], r["main"], r["secondary"], r["total"]) for r in rows])

    curr = data["curriculum"]
    section("三、教材节点")
    table(("节点前缀", "去重节点", "挂载次数", "覆盖题数"),
          [(k, r["distinct_nodes"], r["attachments"], r["questions"]) for k, r in curr["prefixes"].items()])
    group_labels = {"8a": "仅八上", "8b": "仅八下", "8a+ 8b": "八上八下兼挂", "other_only": "仅其他前缀", "none": "未挂节点"}
    table(("互斥覆盖组", "题数"), [(group_labels[k], n) for k, n in curr["exclusive_groups"].items()])

    ed = data["edges"]
    section("四、有向边分布与规则检查")
    table(("源波", "有向边", *TIERS, "默认边", "源波题数", "默认边/题", "实际发边题", "跨波", "跨波默认"),
          [(label, r["edges"], *(r["tiers"][t] for t in TIERS), r["default_edges"], r["questions"],
            fmt(r["default_per_question"]), r["active_sources"], r["cross_wave_edges"], r["cross_wave_default_edges"])
           for label, r in ed["by_wave"].items() if label != "未知" or r["edges"]]
          + [("总计", ed["total"], *(ed["tiers"][t] for t in TIERS), ed["default_edges"],
              data["questions"]["questions"], fmt(ed["default_per_question"]), ed["active_sources"],
              ed["cross_wave_edges"], ed["cross_wave_default_edges"])])
    table(("源波", "目标波", "有向边"), [(r["source_wave"], r["target_wave"], r["edges"]) for r in ed["endpoint_matrix"]])
    table(("等级", "lint 规则", "命中"), [("硬错误", k, v) for k, v in ed["lint_error_types"].items()]
          + [("软告警", k, v) for k, v in ed["lint_warning_types"].items()])
    rev = ed["exact_reverse"]
    table(("精确互逆指标", "数量"), [(k, v) for k, v in rev.items() if k != "tier_combinations"])
    table(("互逆档位组合", "对数"), sorted(rev["tier_combinations"].items()))
    lines.extend(["精确互逆以完整题目与问位四元组反转为准，每对只计一次。跨波只计两端归属均已识别的边。"
                  f"按实际发边题计的默认均值为 {fmt(ed['default_per_active_source'])}。", ""])

    section("五、needs_review 缺陷")
    review = data["needs_review"]
    table(("主因", *WAVE_LABELS, "合计"),
          [(k, *(v[w] for w in WAVE_LABELS), v["total"]) for k, v in review["by_category"].items()])
    lines.extend([f"共 {review['total']} 题，按 reasons 的有序关键词规则逐题归一个主因，保留原理由供复核。", ""])
    table(("波次", "source_key", "主因", "原理由"),
          [(r["wave"], r["source_key"], r["category"], " / ".join(r["reasons"])) for r in review["details"]])

    section("六、正式库只读指纹")
    table(("字段", "值"), data["formal_db"].items())
    lines.extend(["统计运行前后核对主文件 SHA-256、大小、mtime 与 WAL/SHM 存在性。该证据覆盖本次统计运行。", ""])

    section("附录 · 签收与交叉核验")
    table(("波次", "签收记录", "累计题数", "累计边数", "审计文件"),
          [(w, k or "未发现", fmt(rec.get("profiles")), fmt(rec.get("edges")), " / ".join(row["audit_files"]))
           for w, row in data["wave_evidence"].items() for k, rec in (row["commits"].items() or [(None, {})])])
    table(("S7 签收记录", "题数", "前序边", "新增边", "总边"),
          [(k, *(fmt(v.get(f)) for f in ("profiles", "prior_edges", "backfill_edges", "total_edges")))
           for k, v in data["global_commits"].items()] or [("未发现", "N/A", "N/A", "N/A", "N/A")])
    lines.extend([f"- 交叉核验差异：{x}" for x in data["cross_check_findings"]] or ["- 签收计数交叉核验未发现差异。"])
    lines.append("")
    table(("输入文件", "SHA-256"), sorted(data["input_sha256"].items()))
    return "\n".join(lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out-json", type=Path, default=WORK / "final_stats_snapshot.json")
    ap.add_argument("--out-md", type=Path, default=WORK / "final_stats_tables.md")
    ap.add_argument("--strict-2160", action="store_true")
    args = ap.parse_args()
    outputs = [args.out_json.resolve(), args.out_md.resolve()]
    if outputs[0] == outputs[1]:
        ap.error("JSON and Markdown destinations must differ")
    for out in outputs:
        if out.exists():
            ap.error(f"Output already exists: {out}")
        if not out.parent.is_dir():
            ap.error(f"Output directory does not exist: {out.parent}")
        if (out.name == ".gemini_web.lock" or out.is_relative_to(MERGED)
                or out.is_relative_to(ROOT / "waves") or out.is_relative_to(ROOT / "pipeline")
                or out.is_relative_to(FORMAL_DB.parent)):
            ap.error(f"Output points into a read-only data location: {out}")

    try:
        before = stable_formal_db()
        data = snapshot(args.strict_2160, {})
        after = stable_formal_db()
        if before != after:
            raise ValueError("Formal database changed during the statistics run")
        data["formal_db"] = {**before, "unchanged_during_run": True}
        for output, content in zip(outputs, (json.dumps(data, ensure_ascii=False, indent=2), markdown(data))):
            with output.open("x", encoding="utf-8", newline="\n") as stream:
                stream.write(content + "\n")
    except (OSError, ValueError, KeyError) as exc:
        ap.exit(2, f"Stats failed: {exc}\n")
    print(f"profiles={data['questions']['questions']} edges={data['edges']['total']} "
          f"concept_firewall={data['edges']['lint_error_types']['concept_firewall']}")


if __name__ == "__main__":
    main()

