"""Read-only catalog projection for package import review."""
from .catalog_structure import catalog_tree, navigation_path


def preview_structure(existing, changes):
    current = {q['id']: q for q in existing}
    projected = dict(current)
    affected_before, affected_after, moves = set(), set(), {}
    metadata = ('catalog_path', 'catalog_source', 'group', 'chapter', 'lesson')
    for change in changes:
        incoming = change['incoming']; identity = change.get('id')
        old = current.get(identity)
        if old:
            # apply() moves catalog metadata even when local body edits stay.
            projected[identity] = {**old, **{key: incoming.get(key) for key in metadata}}
            affected_before.add(identity)
            before_path, after_path = navigation_path(old), navigation_path(incoming)
            if before_path != after_path:
                key = (tuple(n['title'] for n in before_path), tuple(n['title'] for n in after_path))
                moves[key] = moves.get(key, 0)+1
        else:
            identity = 'incoming:'+change['key']
            projected[identity] = {**incoming, 'id': identity}
        affected_after.add(identity)

    before = catalog_tree(list(current.values()))['sources']
    after = catalog_tree(list(projected.values()))['sources']
    def flatten(nodes):
        result = {}
        for node in nodes:
            if node['kind'] == 'question': continue
            result[node['id']] = node; result.update(flatten(node['children']))
        return result
    before_by_id, after_by_id = flatten(before), flatten(after)
    touched = {key for key, node in before_by_id.items() if affected_before.intersection(node['question_ids'])}
    touched.update(key for key, node in after_by_id.items() if affected_after.intersection(node['question_ids']))
    # Keep each affected lesson's other source totals visible as context, even
    # when that material has no changed questions. Its unrelated columns stay folded out.
    for node in [*before_by_id.values(), *after_by_id.values()]:
        if node['kind'] == 'lesson' and node['id'] in touched:
            touched.update(child['id'] for child in node['children'] if child['kind'] == 'source')
    counts = dict(new=0, reused=0, renamed=0, empty=0)

    def ordered(first, second):
        return list(dict.fromkeys(n['id'] for n in [*first, *second] if n['kind'] != 'question'))

    def build(identity):
        if identity not in touched: return None
        old, fresh = before_by_id.get(identity), after_by_id.get(identity)
        node = fresh or old
        if not old: status = 'new'; counts['new'] += 1
        elif not fresh: status = 'empty'; counts['empty'] += 1
        elif old['title'] != fresh['title']: status = 'renamed'; counts['renamed'] += 1
        else:
            counts['reused'] += 1
            status = 'updated' if set(old['question_ids']) != set(fresh['question_ids']) or old['sources'] != fresh['sources'] else 'unchanged'
        previous_sources = {s['id']: s for s in old['sources']} if old else {}
        next_sources = {s['id']: s for s in fresh['sources']} if fresh else {}
        sources = []
        for key in dict.fromkeys([*previous_sources, *next_sources]):
            a, b = previous_sources.get(key), next_sources.get(key)
            sources.append({'title': (b or a)['title'], 'before': len(a['question_ids']) if a else 0,
                            'after': len(b['question_ids']) if b else 0})
        children = [build(key) for key in ordered(fresh['children'] if fresh else [], old['children'] if old else [])]
        return {'id': identity, 'title': node['title'], 'kind': node['kind'], 'status': status,
                'before_title': old['title'] if old else None,
                'before': len(old['question_ids']) if old else 0, 'after': len(fresh['question_ids']) if fresh else 0,
                'sources': sources, 'children': [child for child in children if child]}

    roots = [build(key) for key in ordered(after, before)]
    return {'roots': [node for node in roots if node], 'counts': counts,
            'before_questions': len(current), 'after_questions': len(projected),
            'moves': [{'before': list(a), 'after': list(b), 'questions': count} for (a,b),count in moves.items()]}
