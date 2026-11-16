"""Source question labels for historical content readers; no layout planner."""
import re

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
