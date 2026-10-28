"""Read-only question type derivation; source groups remain independent."""
import re

QUESTION_TYPES = ('选择题', '填空题', '解答题', '综合题', '待判断')


def preview_question(question):
    """Response-only presentation metadata; never persist inferred types."""
    return dict(question, preview_question_type=question_type(question))


def question_type(question):
    # This explicit note tag is the application's existing manual override.
    # A package-derived section type must not hide an instructor's correction.
    notes=str(question.get('notes') or '')
    tags=list(re.finditer(r'【题型\s*[：:]\s*(选择题|填空题|解答题|综合题|待判断)\s*】',notes))
    automatic_record=notes.lstrip().startswith('【网页模型分类】') and len(tags)==1
    explicit=any(question.get(field) in QUESTION_TYPES for field in ('question_type','type'))
    if tags and not (automatic_record and explicit):
        return tags[-1].group(1)
    for field in ('question_type', 'type'):
        value = question.get(field)
        if value in QUESTION_TYPES:
            return value
    # Only explicit labels count: never infer from options, images or knowledge.
    title = str(question.get('title') or '')
    labels = set(re.findall(r'选择题|填空题|解答题|综合题', title))
    return next(iter(labels)) if len(labels) == 1 else '待判断'
