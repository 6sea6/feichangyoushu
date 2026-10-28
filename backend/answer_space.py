"""Conservative, format-independent answer-space measurements in millimetres.

This is a layout estimate, not a Word pagination engine. Unknown structures never
earn image credit. The result is shared by DOCX and PDF before either is written.
"""
import math
import re
from functools import lru_cache

from PIL import ImageFont

from .exports import Node, TreeParser, BLOCKS, SKIP

LINE_MM = 5.5
PT_MM = 25.4 / 72
FONT_PT = 10.5
TEXT_LINE_MM = FONT_PT * 1.2 * PT_MM
PARAGRAPH_GAP_MM = 2
PAGE_WIDTH_MM = 175


def side_panel_width_mm(widths):
    """Reserve a useful prose column while letting several diagrams share rows."""
    from .figure_layout import FIGURE_GAP_MM, FIGURE_TEXT_GAP_MM, MIN_TEXT_WIDTH_MM
    return min(PAGE_WIDTH_MM - MIN_TEXT_WIDTH_MM - FIGURE_TEXT_GAP_MM,
               sum(widths) + FIGURE_GAP_MM * (len(widths) - 1))


def _classes(node):
    return set(node.attrs.get('class', '').split()) if isinstance(node, Node) else set()


@lru_cache(maxsize=2)
def _font(chinese):
    from .exports import _font_path
    return ImageFont.truetype(str(_font_path(not chinese)), 84)


@lru_cache(maxsize=4096)
def _character_width(char):
    chinese = bool(re.match(r'[\u3400-\u9fff\u3000-\u303f\uff00-\uffef]', char))
    return _font(chinese).getlength(char) / 8 * PT_MM


def _inline_boxes(node):
    """Yield indivisible (width, height) boxes, or None for forced line breaks."""
    if isinstance(node, str):
        for char in re.sub(r'\s+', ' ', node):
            yield _character_width(char), TEXT_LINE_MM
        return
    classes = _classes(node)
    if node.tag in SKIP or classes & {'figure-caption', 'slide-head', 'lesson-label', 'slide-title'}:
        return
    if node.tag == 'br':
        yield None
        return
    if node.tag in {'img', 'svg', 'table', 'pre'}:
        raise ValueError('unsupported inline content')
    if node.tag == 'math' or 'fraction' in classes:
        from .exports import _math_image, _html_to_math
        math_node = node
        if node.tag != 'math':
            children = [child for child in node.children if isinstance(child, Node)]
            if len(children) != 2:
                raise ValueError('unsupported fraction')
            math_node = Node('math', children=[Node('mfrac', children=[_html_to_math(child) for child in children])])
        _, (width, height) = _math_image(math_node)
        scale = FONT_PT / 54 * PT_MM
        yield width * scale, max(TEXT_LINE_MM, height * scale)
        return
    if 'blank' in classes:
        yield max(16,float(node.attrs.get('data-blank-width-mm',16))), TEXT_LINE_MM
        return
    for child in node.children:
        yield from _inline_boxes(child)


def text_height_mm(node, width_mm):
    """Measure wrapping at the narrower Word column; unknown blocks return None.

    Paragraph gaps use the larger PDF value, deliberately preserving space when
    Word and Chromium differ. Formula boxes retain their own height and width.
    """
    if width_mm < 15:
        return None

    def paragraph(items):
        height, used, line_height = 0, 0, TEXT_LINE_MM
        any_content = False
        for item in items:
            any_content = True
            if item is None:
                height += line_height
                used, line_height = 0, TEXT_LINE_MM
                continue
            width, box_height = item
            # An overwide formula cannot be estimated safely as a wrapped word.
            if width > width_mm:
                raise ValueError('unmeasurable formula')
            if used and used + width > width_mm:
                height += line_height
                used, line_height = 0, TEXT_LINE_MM
            used += width
            line_height = max(line_height, box_height)
        return height + line_height + PARAGRAPH_GAP_MM if any_content else 0

    def measure(part):
        if isinstance(part, str):
            return paragraph(_inline_boxes(part)) if part.strip() else 0
        classes = _classes(part)
        if part.tag in SKIP or classes & {'figure-caption', 'slide-head', 'lesson-label', 'slide-title'}:
            return 0
        if 'options' in classes:
            from .exports import _option_columns
            choices=[c for c in part.children if isinstance(c,Node)]
            if not choices:return 0
            columns=_option_columns(choices,width_mm/PT_MM,
                                    lambda value:sum(_character_width(ch) for ch in value)/PT_MM,classes=classes)
            cell_width=(width_mm-3*(columns-1))/columns
            heights=[text_height_mm(c,cell_width) for c in choices]
            if any(h is None for h in heights):raise ValueError('unmeasurable option')
            return sum(max(heights[i:i+columns]) for i in range(0,len(heights),columns))
        if part.tag in {'table', 'pre', 'img', 'svg'} or classes & {
            'options', 'subitems', 'print-layout-right', 'print-layout-side', 'figure-group'
        }:
            raise ValueError('unsupported text layout')
        if any(isinstance(child, Node) and child.tag in BLOCKS for child in part.children):
            # Mixed block and inline children are kept in their actual sequence.
            height, inline = 0, []
            for child in part.children:
                if isinstance(child, Node) and child.tag in BLOCKS:
                    height += paragraph(box for item in inline for box in _inline_boxes(item))
                    inline = []
                    height += measure(child)
                else:
                    inline.append(child)
            return height + paragraph(box for item in inline for box in _inline_boxes(item))
        return paragraph(_inline_boxes(part))

    try:
        return measure(node)
    except (ValueError, OSError, TypeError, ZeroDivisionError):
        return None


def natural_text_widths_mm(node):
    """Widths of explicit prose lines before any image-induced rewrapping.

    Unknown grids/tables cannot prove free space and therefore return None.
    This deliberately does not turn a long natural line into several short ones.
    """
    widths=[];used=0
    def flush():
        nonlocal used
        if used:widths.append(used)
        used=0
    def inline(parts):
        nonlocal used
        for part in parts:
            for box in _inline_boxes(part):
                if box is None:flush()
                else:used+=box[0]
    def visit(part):
        if isinstance(part,str):
            if part.strip():inline([part])
            return
        classes=_classes(part)
        if part.tag in SKIP or classes & {'figure-caption','slide-head','lesson-label','slide-title'}:return
        if part.tag in {'table','img','svg','pre'} or classes & {'options','calculation-items','cols2','cols3','cols4'}:
            raise ValueError('unknown structured line width')
        if any(isinstance(c,Node) and c.tag in BLOCKS for c in part.children):
            for child in part.children:
                if isinstance(child,Node) and child.tag in BLOCKS:flush();visit(child)
                else:inline([child])
            flush()
        else:inline(part.children);flush()
    try:
        visit(node);flush();return widths or None
    except (ValueError,OSError,TypeError,ZeroDivisionError):return None


def _image_sizes(node, asset_dir, inherited_width=38, inherited_role='diagram'):
    """Layout width and visible image height; source panels/options earn no credit."""
    if isinstance(node, str):
        return []
    classes = _classes(node)
    role = node.attrs.get('data-print-role', inherited_role)
    if classes & {'source-panel', 'option-figure', 'options'} or role == 'option':
        return []
    width = float(node.attrs.get('data-print-width-mm', inherited_width))
    if not math.isfinite(width) or not 0<width<=PAGE_WIDTH_MM:
        raise ValueError('未完成纸面尺寸约束，不抵扣答题区')
    if node.tag == 'img':
        from .exports import _raster_image
        _, (w, h) = _raster_image(node.attrs.get('src', ''), asset_dir)
        from .figure_layout import resolve_print_size,panel_grid_from_attrs
        return [resolve_print_size((w,h),role=role,width_mm=width,panel_grid=panel_grid_from_attrs(node.attrs))]
    return [size for child in node.children for size in _image_sizes(child, asset_dir, width, role)]


def figure_rows_mm(sizes, available_mm=PAGE_WIDTH_MM):
    """The same nominal widths and 4mm gaps used by the print exporters."""
    from .figure_layout import FIGURE_GAP_MM
    rows, row, width = [], [], 0
    for size in sizes:
        if size[0] > available_mm:
            raise ValueError('image wider than column')
        if row and (len(row)==4 or width + FIGURE_GAP_MM + size[0] > available_mm + 1e-9):
            rows.append(row)
            row, width = [], 0
        width += (FIGURE_GAP_MM if row else 0) + size[0]
        row.append(size)
    if row:
        rows.append(row)
    return rows


def answer_space_measurement(pages, asset_dir, target=3):
    """Return a shared estimate plus diagnostics for visual regression checks."""
    rows = []

    def credit_rows(sizes, text_height=0, available=PAGE_WIDTH_MM):
        remaining_text = text_height
        for row in figure_rows_mm(sizes, available):
            height = max(item[1] for item in row)
            overlap = min(height, remaining_text)
            remaining_text = max(0, remaining_text - height)
            credit = max(0, height - overlap) / len(row)
            rows.append({'images': len(row), 'height_mm': height,
                         'text_overlap_mm': overlap, 'credit_mm': credit})

    def visit(node):
        if isinstance(node, str):
            return
        classes = _classes(node)
        if classes & {'source-panel', 'option-figure', 'options', 'figure-caption'}:
            return
        if classes & {'print-layout-right', 'print-layout-side'}:
            parts = [child for child in node.children if isinstance(child, Node)]
            panels = [child for child in parts if _classes(child) & {'figure-group', 'print-figures'}]
            text = Node('root', children=[child for child in parts if child not in panels])
            try:
                sizes = [size for panel in panels for size in _image_sizes(panel, asset_dir)]
                if not sizes:
                    return
                # Direct figures share one horizontal side panel. Use the
                # narrower Word text column including its native cell margins.
                from .figure_layout import FIGURE_TEXT_GAP_MM
                panel_width = max((float(p.attrs['data-print-width-mm']) for p in panels
                                   if 'side-figure-panel' in _classes(p)),default=side_panel_width_mm([w for w,_ in sizes]))
                text_height = text_height_mm(text, PAGE_WIDTH_MM - panel_width - FIGURE_TEXT_GAP_MM)
                if text_height is not None:
                    credit_rows(sizes, text_height, panel_width)
            except (ValueError, OSError, TypeError, ZeroDivisionError):
                pass  # Unknown geometry preserves the full answer budget.
            return
        if 'question-figure-panel' in classes:
            for child in node.children:visit(child)
            return
        if 'print-figure-line' in classes or 'print-figures' in classes or 'figure-group' in classes or node.tag == 'img':
            try:
                credit_rows(_image_sizes(node, asset_dir))
            except (ValueError, OSError, TypeError, ZeroDivisionError):
                pass
            return
        # Inline images, tabular content and mixed prose are not free answer area.
        if node.tag in {'table', 'p', 'pre'}:
            return
        # Bare consecutive diagrams are deferred into the same row by Word.
        pending = []
        def flush():
            if pending:
                try:
                    credit_rows(pending)
                except ValueError:
                    pass
                pending.clear()
        for child in node.children:
            if isinstance(child, Node) and child.tag == 'img':
                try:
                    pending.extend(_image_sizes(child, asset_dir))
                except (ValueError, OSError, TypeError, ZeroDivisionError):
                    flush()
            else:
                if isinstance(child, Node) or (isinstance(child, str) and child.strip()):
                    flush()
                visit(child)
        flush()

    for page in pages:
        visit(TreeParser(page['html']).root)
    credit = sum(row['credit_mm'] for row in rows)
    lines = max(0, math.ceil(float(target) - credit / LINE_MM - 1e-9))
    return {'lines': lines, 'credit_mm': credit, 'rows': rows}
