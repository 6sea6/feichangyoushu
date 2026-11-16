"""Retired Python export API. Use the current Rust desktop or course CLI."""
RETIRED_EXPORT_MESSAGE = '旧 Python 排版已移除。请使用“启动斐常有数.cmd”中的题库/组卷导出，或 Rust course preview。'

def export_questions(*args, **kwargs):
    raise RuntimeError(RETIRED_EXPORT_MESSAGE)
