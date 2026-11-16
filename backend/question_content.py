"""Read-only shared validation for imported, edited and restored question content."""
import re
from .content_tree import Node,TreeParser


def content_from_pages(source):
    """Application bodies are derived from the package's single source pages."""
    import copy
    from .course_package import compatibility_pages
    layouts=copy.deepcopy(source['pages']);pages=compatibility_pages(layouts)
    stem=''.join('<div class="source-page">'+page['html']+'</div>' for page in pages)
    return {'course_layout':layouts,'pages':pages,'stem_html':stem,
            'print_layout':copy.deepcopy(source.get('print_layout')),'plain_text':search_text(stem)}


def search_text(markup):
    return re.sub(r'\s+',' ',TreeParser(markup).root.text()).strip()


def validate_question_content(question,asset_dir=None):
    from .course_package import validate_print_layout
    layouts=question.get('course_layout') or []
    known={};page_ids=set();sources=set()
    for page in layouts:
        if page['id'] in page_ids:raise ValueError('正文页ID重复')
        page_ids.add(page['id'])
        for figure in page.get('figures',[]):
            if figure['id'] in known:raise ValueError('图形实例ID重复')
            known[figure['id']]=figure['src'];sources.add(figure['src'])
    if layouts and question.get('print_layout') is not None:
        validate_print_layout(question['print_layout'],layouts)
    def walk(node,figure_id=None):
        if not isinstance(node,Node):return
        if any(key in node.attrs for key in ('data-print-panel-rows','data-print-panel-columns')):
            from .content_tree import panel_grid_from_attrs
            grid=panel_grid_from_attrs(node.attrs);role=node.attrs.get('data-print-role')
            if grid is None or role not in {'composite','flowchart'} or (role=='flowchart' and grid!={'rows':1,'columns':1}):
                raise ValueError('题图panel_grid行列标记或用途无效')
        figure_id=node.attrs.get('data-figure-id',figure_id)
        if figure_id is not None and figure_id not in known:raise ValueError('正文引用不存在的题图实例：'+figure_id)
        if node.tag=='img':
            src=node.attrs.get('src','')
            if not src:raise ValueError('正文图片缺少素材引用')
            if figure_id is not None and src!=known[figure_id]:raise ValueError('正文题图实例与素材不一致')
            sources.add(src)
        for child in node.children:walk(child,figure_id)
    pages=question.get('pages') or [{'html':question.get('stem_html','')}]
    for page in pages:walk(TreeParser(page['html']).root)
    if asset_dir is not None:
        from .content_tree import _image_bytes
        for src in sources:_image_bytes(src,asset_dir)
