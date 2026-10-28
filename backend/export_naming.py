"""Catalog export titles and portable download filenames."""
import re


def catalog_title(questions):
    paths=[q.get('catalog_path') or [] for q in questions]
    common=[]
    for entries in zip(*paths):
        first=entries[0]
        if any((e.get('id'),e.get('kind'))!=(first.get('id'),first.get('kind')) for e in entries[1:]):break
        common.append(first)
    # A paper/lesson remains the document name when only one section or one
    # question is selected; a section name such as “选择题” is not a paper title.
    for entry in reversed(common):
        if entry.get('kind') in ('topic','lesson','chapter','course') and entry.get('title'):
            return str(entry['title'])
    for field in ('lesson','chapter','group'):
        values={str(q.get(field) or '').strip() for q in questions}
        if len(values)==1 and '' not in values:return values.pop()
    return '原资料选题'


def download_stem(title):
    stem=re.sub(r'[<>:"/\\|?*\x00-\x1f]', '_', str(title)).strip().rstrip('. ')[:100].rstrip('. ')
    if not stem:stem='原资料选题'
    if re.fullmatch(r'(?i:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?',stem):stem='_'+stem
    return stem
