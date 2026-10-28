"""Recover numbered exercise semantics, never infer them from question identity.

Only linear inline containers are split. Fractions, roots, powers, annotations
and styled content remain complete subtrees, preserving mathematical meaning.
"""
import re
from dataclasses import dataclass

from .exports import Node

LABEL = re.compile(r'[（(]\s*([1-9][0-9]?)\s*[）)]')
COMPUTATION = re.compile(r'(?:计算|化简|求值|解(?:下列)?(?:方程(?:组)?|不等式(?:组)?)|分解因式|因式分解|通分|约分)\s*[:：。]?\s*$')
LINEAR = {'math', 'mrow'}


@dataclass
class Atom:
    content: object
    math: bool = False

    @property
    def tape(self):
        if isinstance(self.content, str):
            return self.content
        if self.content.tag in {'mo', 'mn', 'mtext', 'mi'}:
            return self.content.text()
        if self.content.tag == 'mspace':
            return ' '
        return '\ufffc'  # Never recognize a label inside a formula subtree.


def _atoms(children, math=False):
    for child in children:
        if isinstance(child, Node) and child.tag in LINEAR and not (set(child.attrs) - {'xmlns'}):
            yield from _atoms(child.children, math or child.tag == 'math')
        else:
            yield Atom(child, math)


def _slice(atoms, start, end):
    result, offset = [], 0
    for atom in atoms:
        size = len(atom.tape)
        left, right = max(start, offset), min(end, offset + size)
        if left < right:
            if left == offset and right == offset + size:
                result.append(atom)
            elif isinstance(atom.content, str):
                result.append(Atom(atom.content[left-offset:right-offset], atom.math))
            else:
                # Only text leaves can be cut; structural formula atoms cannot.
                result.append(Atom(Node(atom.content.tag, dict(atom.content.attrs),
                                        [atom.tape[left-offset:right-offset]]), atom.math))
        offset += size
    return result


def _nodes(atoms):
    result, pending = [], []
    def flush():
        if pending:
            result.append(Node('math', {'xmlns':'http://www.w3.org/1998/Math/MathML'},
                               [Node('mrow', children=list(pending))]))
            pending.clear()
    for atom in atoms:
        if atom.math:
            pending.append(atom.content)
        else:
            flush(); result.append(atom.content)
    flush()
    return result


def _parts(paragraph):
    atoms = list(_atoms(paragraph.children))
    tape = ''.join(atom.tape for atom in atoms)
    matches = [m for m in LABEL.finditer(tape)
               if not tape[:m.start()].rstrip() or tape[:m.start()].rstrip()[-1] in ':：;；']
    if not matches:
        return None
    prefix = _nodes(_slice(atoms, 0, matches[0].start()))
    items = [(int(m[1]), _nodes(_slice(atoms, m.end(), matches[i+1].start() if i+1 < len(matches) else len(tape))))
             for i, m in enumerate(matches)]
    return prefix, items


def normalize_numbered_exercises(root):
    """Compact true labels; group complete, explicitly introduced calculations.

    Prose subquestions remain prose. A bare '(1)+(2)' without an introductory
    computation cue is not reinterpreted as an exercise list.
    """
    def classes(n):
        return set(n.attrs.get('class', '').split()) if isinstance(n, Node) else set()
    if not isinstance(root, Node) or classes(root) & {'options','subitems','source-panel'}:
        return
    for child in root.children:
        normalize_numbered_exercises(child)
    result, index = [], 0
    while index < len(root.children):
        paragraph = root.children[index]
        parsed = _parts(paragraph) if isinstance(paragraph, Node) and paragraph.tag == 'p' else None
        if not parsed:
            result.append(paragraph); index += 1; continue
        prefix, items = parsed
        prefix_text = Node('root', children=prefix).text().strip()
        previous = next((n for n in reversed(result) if isinstance(n, Node) or str(n).strip()), None)
        introduction = prefix_text or (previous.text().strip() if isinstance(previous, Node) and previous.tag == 'p' else '')
        calculation = bool(COMPUTATION.search(introduction))
        cursor = index + 1
        while cursor < len(root.children):
            following = root.children[cursor]
            if isinstance(following, str) and not following.strip():
                cursor += 1; continue
            other = _parts(following) if isinstance(following, Node) and following.tag == 'p' else None
            if not other or Node('root', children=other[0]).text().strip() or other[1][0][0] != items[-1][0] + 1:
                break
            items.extend(other[1]); cursor += 1
        consecutive = [n for n, _ in items] == list(range(items[0][0], items[0][0]+len(items)))
        has_prose = any(re.search(r'[\u3400-\u9fff]', Node('root', children=body).text()) for _, body in items)
        grouped = calculation and consecutive and items[0][0] == 1 and len(items) >= 2 and not has_prose
        # A single leading label in a prose subquestion is unambiguous. Other
        # numeric parentheses need a complete sequence or a computation cue.
        safe = grouped or (not prefix_text and (has_prose or calculation or (consecutive and len(items)>1)))
        if not safe:
            result.append(paragraph); index += 1; continue
        if prefix and prefix_text:
            result.append(Node('p', dict(paragraph.attrs), prefix))
        cells = []
        for number, body in items:
            label = Node('span', {'class':'item-label subquestion-label','data-math-role':'abbreviation'}, [f'({number})'])
            if grouped:
                prompt = Node('p', {'class':'calculation-prompt'}, [label, Node('span', {'class':'item-body'}, body)])
                cells.append(Node('div', {'class':'math-item'}, [prompt]))
            else:
                result.append(Node('p', dict(paragraph.attrs), [label, *body]))
        if grouped:
            result.append(Node('div', {'class':'subitems cols2 calculation-items'}, cells))
        index = cursor
    root.children = result


def configure_calculations(pages, lines):
    """Set a shared column count and per-item working area for both exporters."""
    from .exports import TreeParser, _option_columns
    from .print_content import serialize_print_node, _walk, _classes
    from .answer_space import _character_width, PT_MM
    found = False
    last_is_calculation = False
    for page in pages:
        tree = TreeParser(page['html']).root
        for group in _walk(tree):
            if 'calculation-items' not in _classes(group):
                continue
            found = True
            cells = [c for c in group.children if isinstance(c, Node)]
            for cell in cells:
                cell.children = [child for child in cell.children if 'calculation-space' not in _classes(child)]
            columns = min(2, _option_columns(cells, 175/PT_MM,
                          lambda value:sum(_character_width(ch) for ch in value)/PT_MM))
            group.attrs['class'] = f'subitems cols{columns} calculation-items'
            group.attrs['data-print-columns'] = str(columns)
            for cell in cells:
                # Inline fill-in calculations already provide their answer site.
                if lines and not any('blank' in _classes(n) for n in _walk(cell)):
                    cell.children.append(Node('div', {'class':'calculation-space','data-answer-lines':str(lines)}))
        meaningful = [c for c in tree.children if isinstance(c, Node) or str(c).strip()]
        if meaningful:
            last_is_calculation = isinstance(meaningful[-1], Node) and 'calculation-items' in _classes(meaningful[-1])
        page['html'] = serialize_print_node(tree)
    return found and last_is_calculation
