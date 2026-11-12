"""Create a reviewed metadata-only plan and an isolated copy; no live SQL writes."""
import copy
import hashlib
import json
import shutil
import sqlite3
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PROJECT = ROOT.parent.parent
WORKSPACE = PROJECT / 'dev-runtime/test-data/workspace'
OLD = PROJECT / 'qa/historical-figure-split-20261111/revised'

# Each level follows the actual final crop, not the parent composite's area/count.
JUDGMENTS = {
    'S039-part01': ('standard', '两正方形及斜向辅助线、阴影，七个点名；无密集刻度。'),
    'S039-part02': ('standard', '两正方形内有一定辅助线和阴影，标注清楚，不按原三图总量加级。'),
    'S039-part03': ('standard', '两相邻四边形、上侧阴影和七个点名；常规阅读细节。'),
    'S051-comparison': ('standard', '保留剪拼①②对照；子图中a/b尺寸和虚线按最复杂一幅判为常规。'),
    'S051-part03': ('standard', '两正方形及S1/S2、阴影与点名；保留原常规级。'),
    'S056-part01': ('standard', '坐标轴、四边形和少量虚实辅助线；无密集刻度。'),
    'S056-part02': ('standard', '坐标轴、四边形及两条对角线；无密集刻度。'),
    'S058-part01': ('standard', '直角三角形内有高、角平分线和直角标记；常规辅助线。'),
    'S058-part02': ('simple', '基本直角三角形、一条内部线段及少量字母。'),
    'S060-part01': ('standard', '稀疏坐标示意、垂线及直角标记；无刻度网格。'),
    'S060-part02': ('standard', '稀疏坐标示意、P/Q点及连线；无刻度网格。'),
    'S065-part01': ('standard', '坐标轴和少量三角形连线、点名；无密集细节。'),
    'S065-part02': ('standard', '备用实例同类坐标图，仅图号说明不同；同等阅读细节保持一致。'),
    'S067-part01': ('standard', '坐标轴与三角形内少量对角线；无密集刻度。'),
    'S067-part02': ('complex', '延长三角形与多条交叉线，B/M/N等局部点名密集，保留复杂。'),
    'S068-part01': ('complex', '带完整正负刻度的网格、点与直线方程；保留复杂。'),
    'S068-part02': ('complex', '待作图坐标网格及完整正负刻度仍需清晰；保留复杂。'),
    'S070-part01': ('standard', '单个角平分线作图、少量弧和点名，交点较少。'),
    'S070-part02': ('complex', '多组相交作图弧及射线，局部交点密集，保留复杂。'),
    'S070-part03': ('standard', '简单三角形及中垂线作图弧、少量点名。'),
    'S070-part04': ('complex', '多组弧与虚线三角形叠加，多个交点和点名，保留复杂。'),
    'S071-comparison': ('standard', '剪拼①②保留强关联；按尺寸标注较多的单幅判为常规。'),
    'S071-part03': ('standard', '正方形分割、x/y尺寸箭头及灰色区域；常规细节。'),
    'S072-part01': ('standard', '三角形内若干辅助线、七个点名和直角标记；无密集刻度。'),
    'S072-part02': ('standard', '三角形及外延线、常规点名与直角标记；不按两图合计加级。'),
    'S073-part01': ('simple', '三乘三棋子位置示意，少量格线，无密集刻度；保留简单。'),
    'S073-part02': ('simple', '三乘三棋子位置示意，少量格线，无密集刻度；保留简单。'),
    'S073-part03': ('simple', '三乘三棋子位置示意，少量格线，无密集刻度；保留简单。'),
    'S073-part04': ('simple', '三乘三棋子位置示意，少量格线，无密集刻度；保留简单。'),
    'S074-part01': ('simple', '基本三角形、一条内部线段及四个点名。'),
    'S074-part02': ('standard', '三角形内分割形成多个子三角形，五个点名，保留常规。'),
}

def dump(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2), 'utf8')

def table_manifest(connection):
    result = {}
    for (name,) in connection.execute("select name from sqlite_master where type='table' order by name"):
        rows = connection.execute('select * from "' + name.replace('"', '""') + '"').fetchall()
        encoded = sorted(json.dumps(row, ensure_ascii=False, default=lambda b: {'hex': b.hex()}, separators=(',', ':')) for row in rows)
        result[name] = {'rows': len(rows), 'sha256': hashlib.sha256('\n'.join(encoded).encode()).hexdigest()}
    return result

def main():
    registry = json.loads((OLD / 'review-assets.json').read_text('utf8'))
    assert {a['id'] for a in registry} == set(JUDGMENTS)
    source_by_name = {a['id']: '/assets/' + hashlib.sha256(Path(a['candidate']).read_bytes()).hexdigest() + '.png' for a in registry}
    level_by_src = {source_by_name[k]: value[0] for k, value in JUDGMENTS.items()}
    original_report = json.loads((OLD / '正式更新报告.json').read_text('utf8'))
    live = sqlite3.connect((WORKSPACE / 'bank.sqlite3').as_uri() + '?mode=ro', uri=True)
    snapshot = ROOT / 'before.sqlite3'
    assert not snapshot.exists(), 'Do not overwrite an earlier snapshot'
    snap = sqlite3.connect(snapshot)
    live.backup(snap)
    questions, classifications = [], []
    for previous in original_report['questions']:
        q = dict(json.loads(snap.execute('select payload from questions where id=?', (previous['id'],)).fetchone()[0]), id=previous['id'])
        assert q['print_layout'] == previous['print_layout'], 'Reinspect any intervening metadata changes'
        next_plan = copy.deepcopy(q['print_layout'])
        for figure in next_plan['figures']:
            src = next(f['src'] for p in q['course_layout'] for f in p.get('figures', []) if f['id'] == figure['id'])
            figure['complexity'] = level_by_src[src]
        questions.append({'before': q, 'print_layout': next_plan})
    for asset in registry:
        name = asset['id']; src = source_by_name[name]
        refs = [{'question': item['before']['id'], 'figure': f['id'], 'old_complexity': next(h['complexity'] for h in item['before']['print_layout']['figures'] if h['id'] == f['id'])} for item in questions for f in item['print_layout']['figures'] if any(x['id'] == f['id'] and x['src'] == src for p in item['before']['course_layout'] for x in p.get('figures', []))]
        classifications.append({'asset': name, 'src': src, 'complexity': JUDGMENTS[name][0], 'reason': JUDGMENTS[name][1], 'instances': refs})
    plan = {'font_directory': str(PROJECT / 'crates/desktop/resources/fonts'), 'questions': questions, 'classifications': classifications}
    dump(ROOT / 'plan.json', plan)
    assets = {str(p.relative_to(WORKSPACE / 'assets')): hashlib.sha256(p.read_bytes()).hexdigest() for p in (WORKSPACE / 'assets').rglob('*') if p.is_file()}
    dump(ROOT / 'before-manifest.json', {'tables': table_manifest(snap), 'assets': assets})
    isolated = ROOT / 'isolated-workspace';isolated.mkdir();(isolated / 'assets').mkdir()
    dest = sqlite3.connect(isolated / 'bank.sqlite3');snap.backup(dest);dest.close()
    needed = {f['src'] for item in questions for p in item['before']['course_layout'] for f in p.get('figures', [])}
    for src in needed:
        shutil.copy2(WORKSPACE / src.lstrip('/'), isolated / src.lstrip('/'))
    summary = {'reviewed_assets': len(classifications), 'changed_assets': sum(any(i['old_complexity'] != a['complexity'] for i in a['instances']) for a in classifications), 'changed_instances': sum(i['old_complexity'] != a['complexity'] for a in classifications for i in a['instances']), 'changed_questions': sum(i['before']['print_layout'] != i['print_layout'] for i in questions), 'final_levels': dict(Counter(a['complexity'] for a in classifications))}
    dump(ROOT / 'summary.json', summary);print(json.dumps(summary))
    snap.close();live.close()

if __name__ == '__main__':
    main()
