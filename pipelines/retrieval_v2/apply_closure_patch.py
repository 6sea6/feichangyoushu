"""Deterministic S6 closure engine: apply declarative patch across shards/wave/merged,
cleanly rebuild work/ws_current, verify native validate + double idempotent import + round-trip."""
from __future__ import annotations

import copy
from common import *
from cumulative import earlier, cumulative, import_twice
from lint_edges import lint_entries

FORMAL_DB = PROJECT / "dev-runtime/test-data/workspace/bank.sqlite3"


def edge_key(e: dict) -> tuple[str, str, str, str]:
    return (e["source_key"], e["source_scope"], e["target_key"], e["target_scope"])


def formal_fingerprint(path: Path) -> dict:
    snapshot = {}
    for file in (path, path.with_name(path.name + "-wal"), path.with_name(path.name + "-shm")):
        try:
            stat = file.stat()
        except FileNotFoundError:
            if file == path:
                raise
            snapshot[file.name] = {"exists": False, "size": None, "mtime_ns": None}
            continue
        state = {"exists": True, "size": stat.st_size, "mtime_ns": stat.st_mtime_ns}
        if file == path:
            with file.open("rb") as stream:
                sha = hashlib.sha256()
                for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                    sha.update(chunk)
                state["sha256"] = sha.hexdigest()
        snapshot[file.name] = state
    return snapshot


def verify_formal_fingerprint(path: Path, expected: dict) -> None:
    if formal_fingerprint(path) != expected:
        raise RuntimeError("Formal DB fingerprint changed unexpectedly")


def validate_profile_keys(shard_keys: set[str], wave_keys: set[str], patch_keys: set[str]) -> None:
    missing = patch_keys - (shard_keys & wave_keys)
    if missing:
        raise ValueError(f"Profile patches missing from shards or sidecar: {sorted(missing)}")
    if shard_keys != wave_keys:
        raise ValueError(
            f"Profile shard/sidecar key mismatch: shard-only={sorted(shard_keys - wave_keys)}, "
            f"sidecar-only={sorted(wave_keys - shard_keys)}"
        )


def source_shard_index(w: Path, shard_files: list[str]) -> dict[str, str]:
    index = {}
    for name in shard_files:
        path = w / "edges/shards" / name
        if not path.is_file():
            continue
        packet = read(path)
        for source in packet["sources"]:
            qid = source["id"]
            key = packet["documents"][str(qid)]["source_key"]
            index[key] = name
    return index


def upsert_edge(entries_by_key: dict, entries: list[dict], entry: dict) -> bool:
    key = edge_key(entry)
    if key in entries_by_key:
        entries_by_key[key].update(entry)
        return False
    entries.append(entry)
    entries_by_key[key] = entry
    return True


def apply_profile_patch(ent: dict, spec: dict) -> None:
    before_html = ent["solution_draft"]["html"]
    before_bindings = {k: copy.deepcopy(ent[k]) for k in ("source_key", *BINDINGS)}

    if "status" in spec:
        ent["status"] = spec["status"]
    if "reasons" in spec:
        ent["reasons"] = list(spec["reasons"])
    if "domain" in spec:
        ent["domain"] = spec["domain"]
    if "curriculum_nodes" in spec:
        ent["curriculum_nodes"] = list(spec["curriculum_nodes"])
    for node in spec.get("add_curriculum_nodes", []):
        if node not in ent["curriculum_nodes"]:
            ent["curriculum_nodes"].append(node)
    for node in spec.get("remove_curriculum_nodes", []):
        ent["curriculum_nodes"] = [n for n in ent["curriculum_nodes"] if n != node]

    for pp in spec.get("part_patches", []):
        target_scope = pp.get("scope")
        matched = 0
        for p in ent["parts"]:
            if target_scope is None or p["scope"] == target_scope:
                matched += 1
                for fld in ("goal", "model_id", "solution_summary"):
                    if fld in pp:
                        p[fld] = pp[fld]
                if "secondary_models" in pp:
                    p["secondary_models"] = list(pp["secondary_models"])
                for m in pp.get("add_secondary_models", []):
                    if m != p["model_id"] and m not in p["secondary_models"]:
                        p["secondary_models"].append(m)
                for m in pp.get("remove_secondary_models", []):
                    p["secondary_models"] = [x for x in p["secondary_models"] if x != m]
                if "taxonomy_intents" in pp:
                    p["taxonomy_intents"] = list(pp["taxonomy_intents"])
        assert matched > 0, f"Part patch did not match scope={target_scope!r} on {ent['source_key']}"

    # Hard immutability invariant
    assert ent["solution_draft"]["html"] == before_html, f"answer_html mutated on {ent['source_key']}"
    for k, v in before_bindings.items():
        assert ent[k] == v, f"binding {k} mutated on {ent['source_key']}"


def rebuild_ws_current(sc_path: Path, edges_path: Path) -> dict:
    checkpoint(WS)
    with closing(sqlite3.connect(WS / "bank.sqlite3")) as db:
        for tbl in ("recommendation_feedback", "recommendation_edges", "solution_drafts", "retrieval_profiles"):
            db.execute(f"delete from {tbl}")
        db.commit()
    checkpoint(WS)
    p_imp = import_twice(WS, "import", sc_path)
    e_val = native("edges-validate", WS, "--sidecar", edges_path)
    e_imp = import_twice(WS, "edges-import", edges_path)
    checkpoint(WS)
    return {"profile_imports": p_imp, "edges_validate": e_val, "edge_imports": e_imp}


def main() -> None:
    ap = cli()
    ap.add_argument("--patch", type=Path, required=True)
    args = ap.parse_args()
    if WS.resolve() == FORMAL_DB.parent.resolve():
        raise RuntimeError("Closure workspace resolves to the formal DB directory")
    formal_before = formal_fingerprint(FORMAL_DB)
    w = wave(args.wave)
    patch = read(args.patch)

    with closing(sqlite3.connect(f"file:{(RO / 'bank.sqlite3').as_posix()}?mode=ro", uri=True)) as db:
        qid_to_key = dict(db.execute("select id, source_key from questions"))

    # Normalize profile_patches keys to source_key
    prof_patches: dict[str, dict] = {}
    for k, v in (patch.get("profile_patches") or {}).items():
        sk = qid_to_key[int(k)] if str(k).isdigit() else k
        prof_patches[sk] = v

    with lock(WORK / ".merge.lock"):
        earlier(w.name)

        # 1. Patch classify shard outputs & rebuild wave sidecar.json
        patched_profiles = 0
        wave_entries: list[dict] = []
        profile_writes: dict[Path, dict] = {}
        shard_files = read(w / "classify/shards_index.json")
        for sf in shard_files:
            out_p = w / "classify/outputs" / sf
            doc = read(out_p)
            dirty = False
            for ent in doc["entries"]:
                if ent["source_key"] in prof_patches:
                    apply_profile_patch(ent, prof_patches[ent["source_key"]])
                    patched_profiles += 1
                    dirty = True
            if dirty:
                profile_writes[out_p] = doc
            wave_entries.extend(doc["entries"])

        # Re-read wave sidecar and apply same patches (preserving exact aligned structure)
        wave_sc = read(w / "sidecar.json")
        by_key_shard = {e["source_key"]: e for e in wave_entries}
        wave_keys = {e["source_key"] for e in wave_sc["entries"]}
        if len(by_key_shard) != len(wave_entries) or len(wave_keys) != len(wave_sc["entries"]):
            raise ValueError("Duplicate profile source_key in classification shards or sidecar")
        validate_profile_keys(set(by_key_shard), wave_keys, set(prof_patches))
        for ent in wave_sc["entries"]:
            if ent["source_key"] in prof_patches:
                apply_profile_patch(ent, prof_patches[ent["source_key"]])
        assert len(wave_sc["entries"]) == WAVES[w.name]
        wave_nr_keys = {e["source_key"] for e in wave_sc["entries"] if e["status"] != "usable"}

        # 2. Patch edge shard outputs & rebuild wave edges.json
        edge_patch_list = patch.get("edge_patches") or []
        for ep in edge_patch_list:
            for fld in ("source_key", "target_key"):
                if str(ep[fld]).isdigit():
                    ep[fld] = qid_to_key[int(ep[fld])]

        auto_demote = patch.get("auto_demote_needs_review_edges", True)
        demoted_nr = 0
        patched_edges = 0
        edge_shard_files = read(w / "edges/shards_index.json")
        new_wave_edges: list[dict] = []

        # Index shard by source_key for add_edges
        shard_docs: dict[str, dict] = {}
        source_to_shard: dict[str, str] = {}
        for esf in edge_shard_files:
            doc = read(w / "edges/outputs" / esf)
            shard_docs[esf] = doc
            for e in doc["entries"]:
                source_to_shard[e["source_key"]] = esf

        reason_repls = patch.get("reason_replacements") or []
        edge_matches = [0] * len(edge_patch_list)
        for esf, doc in shard_docs.items():
            for e in doc["entries"]:
                for rr in reason_repls:
                    if rr["old"] in e.get("reason_zh", ""):
                        e["reason_zh"] = e["reason_zh"].replace(rr["old"], rr["new"])
                        patched_edges += 1
                if auto_demote and e["tier"] in ("equivalent", "variant") and (
                    e["source_key"] in wave_nr_keys or e["target_key"] in wave_nr_keys
                ):
                    e["tier"] = "related"
                    demoted_nr += 1
                for index, ep in enumerate(edge_patch_list):
                    if e["source_key"] == ep["source_key"] and e["target_key"] == ep["target_key"]:
                        if ep.get("old_source_scope") and e["source_scope"] != ep["old_source_scope"]:
                            continue
                        if ep.get("old_target_scope") and e["target_scope"] != ep["old_target_scope"]:
                            continue
                        for fld in ("source_scope", "target_scope", "tier", "reason_zh", "diff_zh"):
                            if fld in ep:
                                e[fld] = ep[fld]
                        patched_edges += 1
                        edge_matches[index] += 1
        for ep, matched in zip(edge_patch_list, edge_matches):
            if not matched:
                raise ValueError(f"Edge patch did not match: {ep}")

        # Add any new multi-part edges
        added_edges = 0
        cand = read(w / "candidates.json")
        docs_by_key = {d["source_key"]: d for d in cand["documents"]}
        edges_by_key = {
            edge_key(e): e for doc in shard_docs.values() for e in doc["entries"]
        }
        packet_index = None
        for ae in patch.get("add_edges") or []:
            sk = qid_to_key[int(ae["source_key"])] if str(ae["source_key"]).isdigit() else ae["source_key"]
            tk = qid_to_key[int(ae["target_key"])] if str(ae["target_key"]).isdigit() else ae["target_key"]
            entry = {
                "source_key": sk,
                "source_scope": ae["source_scope"],
                "target_key": tk,
                "target_scope": ae["target_scope"],
                "tier": ae["tier"],
                "reason_zh": ae["reason_zh"],
                "diff_zh": ae["diff_zh"],
                "source_digest": docs_by_key[sk]["content_digest"],
                "source_asset_hashes": docs_by_key[sk]["asset_hashes"],
                "target_digest": docs_by_key[tk]["content_digest"],
                "target_asset_hashes": docs_by_key[tk]["asset_hashes"],
                "judged_at": ae.get("judged_at", "2026-12-08"),
                "provenance": ae.get(
                    "provenance",
                    "全库 V2 离线候选精判（审计闭环补边）；核读源题/候选题面与自检解析，非教师审核；top12",
                ),
            }
            esf = source_to_shard.get(sk)
            if esf is None:
                if packet_index is None:
                    packet_index = source_shard_index(w, edge_shard_files)
                esf = packet_index.get(sk) or edge_shard_files[0]
                source_to_shard[sk] = esf
            if upsert_edge(edges_by_key, shard_docs[esf]["entries"], entry):
                added_edges += 1
            else:
                patched_edges += 1

        # All explicit patches must resolve before writing any output.
        for out_p, doc in profile_writes.items():
            write(out_p, doc)
        write(w / "sidecar.json", wave_sc)
        sc_cum = cumulative(w, "sidecar")
        write(w / "pending_sidecar.json", sc_cum)
        all_profiles = {e["source_key"]: e for e in sc_cum["entries"]}

        for esf in edge_shard_files:
            write(w / "edges/outputs" / esf, shard_docs[esf])
            new_wave_edges.extend(shard_docs[esf]["entries"])

        write(w / "edges.json", payload(new_wave_edges, edges=True))
        edges_cum = cumulative(w, "edges")
        write(w / "pending_edges.json", edges_cum)

        # 3. Deterministic firewall & full lint check
        wave_lint = lint_entries(new_wave_edges, all_profiles)
        cum_lint = lint_entries(edges_cum["entries"], all_profiles)
        fw_errors = [x for x in cum_lint["errors"] if x["code"] == "concept_firewall"]
        write(
            w / "concept_firewall.json",
            {"checked": len(new_wave_edges), "cumulative_checked": len(edges_cum["entries"]), "violations": len(fw_errors), "pairs": fw_errors},
        )
        assert wave_lint["error_count"] == 0, f"Wave edge lint errors: {wave_lint['errors'][:5]}"
        assert cum_lint["error_count"] == 0, f"Cumulative edge lint errors: {cum_lint['errors'][:5]}"

        # 4. Native validate + clean ws_current rebuild + idempotent double-import + round-trip
        wave_val = native("validate", RO, "--sidecar", w / "sidecar.json")
        cum_val = native("validate", RO, "--sidecar", w / "pending_sidecar.json")
        rebuild = rebuild_ws_current(w / "pending_sidecar.json", w / "pending_edges.json")
        actual = native_file("edges-export", WS, w / "edges_roundtrip.json")["entries"]
        expected = {edge_key(e): e for e in edges_cum["entries"]}
        assert len(actual) == len(expected) and {edge_key(e): e for e in actual} == expected, "Round-trip mismatch!"

        # 5. Publish merged files & commit.json
        verify_formal_fingerprint(FORMAL_DB, formal_before)
        write(MERGED / "v2_merged_sidecar.json", sc_cum)
        write(MERGED / "v2_merged_edges.json", edges_cum)
        commit_doc = {
            "wave": w.name,
            "profiles": len(all_profiles),
            "edges": len(actual),
            "formal_db_fingerprint": formal_before,
            "closure_summary": {
                "patched_profiles": patched_profiles,
                "patched_edges": patched_edges,
                "added_edges": added_edges,
                "demoted_needs_review_edges": demoted_nr,
                "wave_usable": sum(1 for e in wave_sc["entries"] if e["status"] == "usable"),
                "wave_needs_review": len(wave_nr_keys),
                "wave_lint_warnings": wave_lint["warning_types"],
            },
            "validation": {
                "wave_profile_validate": wave_val,
                "cumulative_profile_validate": cum_val,
                "validate": rebuild["edges_validate"],
                "imports": rebuild["edge_imports"],
                "profile_imports": rebuild["profile_imports"],
            },
        }
        write(w / "audit/commit.json", commit_doc)
        verify_formal_fingerprint(FORMAL_DB, formal_before)
    print(json.dumps(commit_doc["closure_summary"] | {"profiles": len(all_profiles), "edges": len(actual), "formal_db_untouched": True}, ensure_ascii=False))


if __name__ == "__main__":
    main()
