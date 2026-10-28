"""Pack section subheadings and question links without adding navigation pages."""
import math
import re
import unicodedata


def label(question, fallback='?'):
    """Read source numbering; local database IDs and export order are unrelated."""
    value = None
    for field in ('label', 'number'):
        candidate = question.get(field)
        if candidate is not None and not isinstance(candidate, bool) and str(candidate).strip():
            value = str(candidate).strip()
            break
    if value is None:
        # Legacy structured titles keep their source number after this separator.
        _, separator, suffix = str(question.get('title', '')).rpartition(' · ')
        if separator and re.match(r'^(?:第\s*)?\d', suffix):value = suffix.strip()
    if value is None:value = str(fallback)
    wrapped = re.fullmatch(r'第\s*(\d+)\s*题', value)
    return wrapped[1] if wrapped else value


def lines(text, size, width):
    # Reserve the narrowest five-column width and the largest touch target at
    # supported classroom viewports. Actual exports are also browser-verified.
    units = sum(1 if unicodedata.east_asian_width(c) in ('W', 'F') else .3 if c.isspace() else .65 for c in text)
    return max(1, math.ceil(units * size / width))


def section_blocks(node, parents=()):
    if node['questions']:
        yield (' · '.join(parents), node['questions'])
    for child in node['children'].values():
        yield from section_blocks(child, parents + (child['title'],))


def plan_columns(node, has_sources=False, labels=None):
    """Return same-level pages, preserving all semantic sections and question order."""
    context = node.get('context', '')
    header = 45 + (29 if context else 0) + 24 + lines(node['title'], 43, 1452) * 55.9 + 27 + 22
    if not context:
        header += 12  # The first h1 margin collapses through the header.
    height = min(464, 697 - header - (94 if has_sources else 30))
    if height < 150:
        raise ValueError('目录题头过长，无法容纳题号；请保留合理的章节或课时名称')
    # Old catalog records can already carry a pagination suffix. Display the
    # plain heading in every column without changing stored names or grouping.
    groups = [(re.sub(r'\s*[（(]续[）)]\s*$', '', child['title']), list(section_blocks(child)))
              for child in node['children'].values()]
    if node['questions']:
        groups.append(('题目', [('', node['questions'])]))
    if labels is None:
        labels = {id(q):label(q,index) for _,blocks in groups for _,questions in blocks
                  for index,q in enumerate(questions,1)}
    # 44 screen pixels at the narrowest supported classroom viewport.
    touch_height = math.ceil(44 / min((1280-138)/1600, (720-24)/900))

    def pack(slots):
        width = (1452 - 20 * (slots - 1)) / slots - 37
        result = []
        def block_height(subtitle, questions):
            total = (lines(subtitle, 22, width) * 28.6 + 16) if subtitle else 0
            for index in range(0, len(questions), 2):
                total += max(touch_height, max(lines(labels[id(q)], 24, (width - 12)/2 - 22) * 29 + 24
                                     for q in questions[index:index+2]))
                if index: total += 12
            return total
        for heading, blocks in groups:
            column = None
            for subtitle, questions in blocks:
                for question in questions:
                    if column is None:
                        column = dict(base=heading, title=heading, blocks=[])
                    candidate = [dict(title=b['title'], questions=list(b['questions'])) for b in column['blocks']]
                    if candidate and candidate[-1]['title'] == subtitle:
                        candidate[-1]['questions'].append(question)
                    else:
                        candidate.append(dict(title=subtitle, questions=[question]))
                    used = 43 + lines(column['title'], 27, width)*35.1 + 24
                    used += sum(block_height(b['title'], b['questions']) for b in candidate)
                    count = sum(len(b['questions']) for b in candidate)
                    if used > height or count > 10:
                        if not column['blocks']:
                            return None
                        result.append(column)
                        column = dict(base=heading, title=heading, blocks=[])
                        candidate = [dict(title=subtitle, questions=[question])]
                        used = 43 + lines(column['title'],27,width)*35.1 + 24 + block_height(subtitle,[question])
                        if used > height:return None
                    column['blocks'] = candidate
            if column is not None:result.append(column)
        return result

    slots = 5
    columns = pack(slots)
    if columns is None:
        slots = 1
        columns = pack(slots)
    if columns is None:
        raise ValueError('目录栏目名称过长，无法容纳题号')
    return [columns[i:i+slots] for i in range(0,len(columns),slots)] or [[]], height
