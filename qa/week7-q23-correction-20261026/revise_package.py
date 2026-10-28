"""Correct one editable subquestion while preserving every other package value."""
from pathlib import Path
import copy
import hashlib
import json
import zipfile

ROOT = Path(__file__).resolve().parents[2]
WORK = Path(__file__).resolve().parent
SOURCE = ROOT / '题库数据包/全部题库-1263题-直接导入.zip'
OUTPUT = SOURCE.with_name('全部题库-1263题-直接导入-修正版.zip')
sha = lambda raw: hashlib.sha256(raw).hexdigest()


def differences(before, after, path=''):
    if type(before) is not type(after):
        return [path]
    if isinstance(before, dict):
        assert before.keys() == after.keys(), path
        return [d for key in before for d in differences(before[key], after[key], f'{path}/{key}')]
    if isinstance(before, list):
        assert len(before) == len(after), path
        return [d for i, (a, b) in enumerate(zip(before, after)) for d in differences(a, b, f'{path}/{i}')]
    return [] if before == after else [path]


source_hash = sha(SOURCE.read_bytes())
with zipfile.ZipFile(SOURCE) as original:
    before = json.loads(original.read('manifest.json'))
    after = copy.deepcopy(before)
    index = next(i for i, q in enumerate(after['questions']) if q['id'] == 'week7-q23')
    question = after['questions'][index]
    old = '求证：<i>D</i> 为 <i>CE</i> 的中点。'
    new = '求证：点<i>F</i>为<i>CE</i>的中点.'
    assert question['pages'][0]['html'].count(old) == 1
    question['pages'][0]['html'] = question['pages'][0]['html'].replace(old, new, 1)
    assert before['course']['revision'] == 1
    after['course']['revision'] = 2
    expected = ['/course/revision', f'/questions/{index}/pages/0/html']
    changed = differences(before, after)
    assert sorted(changed) == sorted(expected), changed
    assert len(after['questions']) == 1263
    assert not OUTPUT.exists(), f'Refusing to overwrite {OUTPUT}'
    with zipfile.ZipFile(OUTPUT, 'x') as corrected:
        corrected.comment = original.comment
        for entry in original.infolist():
            raw = original.read(entry.filename)
            if entry.filename == 'manifest.json':
                raw = json.dumps(after, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')
            corrected.writestr(copy.copy(entry), raw)
    with zipfile.ZipFile(OUTPUT) as corrected:
        assert original.namelist() == corrected.namelist()
        assert json.loads(corrected.read('manifest.json')) == after
        identical = 0
        for name in original.namelist():
            if name != 'manifest.json':
                assert original.read(name) == corrected.read(name), name
                identical += 1
        assert corrected.testzip() is None

assert sha(SOURCE.read_bytes()) == source_hash
report = dict(source=str(SOURCE), output=str(OUTPUT), source_sha256=source_hash,
              output_sha256=sha(OUTPUT.read_bytes()), questions=1263, assets=len(after['assets']),
              originals=len(after['originals']), changed_paths=changed,
              identical_non_manifest_entries=identical, old_text=old, new_text=new,
              source_unchanged=True, revision=2)
(WORK / 'package-diff.json').write_text(json.dumps(report, ensure_ascii=False, indent=2), 'utf-8')
print(json.dumps(report, ensure_ascii=False, indent=2))
