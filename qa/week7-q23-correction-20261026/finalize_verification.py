"""Summarize the completed native import and actual rendering checks."""
from pathlib import Path
import hashlib
import json
import re
import sqlite3
import zipfile

WORK = Path(__file__).resolve().parent
load = lambda name: json.loads((WORK / name).read_text('utf-8-sig'))
diff = load('package-diff.json')
assert hashlib.sha256(Path(diff['source']).read_bytes()).hexdigest() == diff['source_sha256']
assert hashlib.sha256(Path(diff['output']).read_bytes()).hexdigest() == diff['output_sha256']
assert load('validate.json')['valid']
upgrade, repeat = load('import-upgrade.json'), load('import-repeat.json')
assert (upgrade['new'], upgrade['updated'], upgrade['kept_local']) == (0, 1, 0)
assert (repeat['new'], repeat['updated'], repeat['kept_local']) == (0, 0, 0)
before = load('before-upgrade-questions.json')
after = load('after-upgrade-questions.json')
assert len(before) == len(after) == 1263
for old, new in zip(before, after):
    assert old[:2] == new[:2]
    if not new[1].endswith(':week7-q23'):
        a, b = json.loads(old[2]), json.loads(new[2])
        # The normal importer adds its package provenance key to old records.
        a.pop('package_source_key', None)
        b.pop('package_source_key', None)
        assert a == b, new[1]
with sqlite3.connect((WORK / 'upgrade-workspace/bank.sqlite3').as_uri() + '?mode=ro', uri=True) as connection:
    connection.execute('PRAGMA query_only=ON')
    rows = connection.execute('SELECT id,source_key,payload FROM questions ORDER BY id').fetchall()
    assert len(rows) == 1263
    assert [tuple(row) for row in after] == rows
    dataset = json.loads(connection.execute('SELECT payload FROM datasets').fetchone()[0])
    assert dataset['revision'] == 2
    target = json.loads(next(row[2] for row in rows if row[1].endswith(':week7-q23')))
with zipfile.ZipFile(diff['output']) as package:
    manifest = json.loads(package.read('manifest.json'))
    published = next(q for q in manifest['questions'] if q['id'] == 'week7-q23')
assert target['course_layout'][0]['html'] == published['pages'][0]['html']
html = load('html-check.json')
assert html['errors'] == []
pattern = r'求证：点\s*F\s*为\s*CE\s*的中点\.'
assert re.search(pattern, html['text'])
printed = load('print-check.json')
for item in printed.values():
    assert item['pages'] == 1 and item['rendered'] and re.search(pattern, item['text'])
renderer = load('docx-render/renderer.json')
report = dict(
    package=diff, native_validation='passed',
    native_upgrade=dict(new=0, updated=1, kept_local=0, questions=1263, stable_local_ids_preserved=True),
    native_repeat_import=dict(new=0, updated=0, kept_local=0, questions=1263, records_unchanged=True),
    other_question_content_unchanged=True,
    import_provenance_note='Current importer adds package_source_key metadata; all other fields of the 1262 unaffected questions are identical.',
    html=dict(passed=True, viewport=html['viewport'], script_errors=[]),
    pdf=dict(passed=True, pages=1, visually_inspected=True),
    docx=dict(passed=True, pages=1, visually_inspected=True, actual_renderer='WPS Office', renderer_path=renderer['path']),
    render_note='Bundled DOCX renderer could not find LibreOffice. Native WPS exported successfully; Quit returned an RPC error after the PDF and renderer evidence were saved.',
    formal_workspace_modified=False,
    limits='Only the affected question was rendered. No full-library export, touch-device test, or unrelated workflow retest.'
)
(WORK / 'verification.json').write_text(json.dumps(report, ensure_ascii=False, indent=2), 'utf-8')
(WORK / '验收记录.md').write_text(
    '# 第7周周末作业第23题订正验收\n\n'
    '仅将第（2）问改为“求证：点F为CE的中点.”，保留原有数学文字格式。\n\n'
    '- 发布包1263题，课程revision为2；稳定ID与目录不变。\n'
    '- 清单仅目标正文与revision两处变化；665个图片、原稿条目逐字节一致，原ZIP哈希不变。\n'
    '- Rust原生校验通过；独立临时库从旧版升级：新增0题、更新1题、保留本地0题。\n'
    '- 同包重复导入：新增0题、更新0题；1263题及记录保持不变。\n'
    '- 受影响题通过Rust公共导出入口生成HTML、PDF、Word；HTML实际打开且无脚本错误，PDF与WPS渲染的Word均已逐页目视检查。\n'
    '- 当前导入器为旧记录补充package_source_key来源元数据；其余1262题的其他字段相同。\n'
    '- 验证仅使用本目录的独立题库，未修改正式题库；未重复全库导出或进行触控实机测试。\n\n'
    f'修正版SHA256：`{diff["output_sha256"]}`\n', 'utf-8')
print(json.dumps({'verified': True, 'questions': 1263, 'updated': 1, 'repeat_new': 0, 'repeat_updated': 0}, ensure_ascii=False))
