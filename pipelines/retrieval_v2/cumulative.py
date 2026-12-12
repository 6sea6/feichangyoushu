"""Rebuild cumulative artifacts from the baseline plus committed wave files."""
from common import *

def earlier(name):
    ordered = list(WAVES)
    i = ordered.index(name)
    if any((wave(n)/"sidecar.json").exists() for n in ordered[i+1:]):
        raise ValueError("A later wave already entered cumulative processing")
    prev = [wave(n) for n in ordered[:i]]
    for w in prev:
        assert (w/"audit/commit.json").is_file(), f"Finish {w.name} first"
    return prev

def cumulative(w,filename):
    previous = earlier(w.name)
    baseline = read(MERGED/"baseline_492_sidecar.json")["entries"]
    prior_keys = {e["source_key"] for e in baseline}
    for prior in previous:
        prior_keys.update(e["source_key"] for e in read(prior/"sidecar.json")["entries"])
    wave_keys = {e["source_key"] for e in read(w/"sidecar.json")["entries"]}
    assert not wave_keys.intersection(prior_keys)
    saved = read(MERGED/f"v2_merged_{filename}.json")["entries"]
    assert all(e["source_key"] in prior_keys|wave_keys for e in saved)
    keep = [e for e in saved if e["source_key"] in prior_keys]
    if filename=="sidecar":
        assert {e["source_key"] for e in keep}==prior_keys
    else:
        expected_count = len(read(MERGED/"baseline_492_edges.json")["entries"])
        expected_count += sum(len(read(prior/"edges.json")["entries"]) for prior in previous)
        assert len(keep)==expected_count
    return payload(keep+read(w/f"{filename}.json")["entries"],edges=filename=="edges")

def import_twice(ws,cmd,path):
    first = native(cmd,ws,"--sidecar",path)
    second = native(cmd,ws,"--sidecar",path)
    assert second["applied"]==0 and second["unchanged"]==len(read(path)["entries"]),second
    checkpoint(ws)
    return [first,second]
