"""Contextual typography for page citations, without changing their spelling."""
import re

from .content_tree import Node

REFERENCE = re.compile(r'(?<![A-Za-z0-9_])(?P<marker>[Pp]{1,2}\.?)\s*\d+(?:\s*[–—\-~～至、,，]\s*\d+)*(?![A-Za-z0-9_])')
CUE = re.compile(r'(?:教+材+|课+本+|教+科+书+|参考书|参见|参考|见)\s*$')
BLOCKED = {'msub','msup','msubsup','mfrac','msqrt','mroot','mmultiscripts','annotation','svg','script','style'}
BLOCKS = {'p','div','section','li','td','th','h1','h2','h3','br'}


def normalize_page_references(root):
    """Mark page abbreviations upright; mathematical P, p and indices stay intact.

    Bare P117 requires a page cue or a following 页. Dotted p./pp. is recognized
    as a citation. Structural math and expressions with operators are excluded.
    """
    pieces, leaves, offset = [], [], 0
    def append(text):
        nonlocal offset
        pieces.append(text);offset += len(text)
    def collect(node, ancestors=()):
        if node.tag in BLOCKED:
            append('\ufffc');return
        if node.tag in BLOCKS:append('\n')
        for index, child in enumerate(node.children):
            if isinstance(child, str):
                leaves.append((offset,offset+len(child),node,index,ancestors+(node,),child))
                append(child)
            else:
                collect(child,ancestors+(node,))
        if node.tag in BLOCKS:append('\n')
    collect(root)
    tape = ''.join(pieces)
    edits = {}
    for match in REFERENCE.finditer(tape):
        before = tape[:match.start()].split('\n')[-1]
        following = tape[match.end():]
        if not (CUE.search(before) or following.startswith('页') or '.' in match['marker']):
            continue
        affected = [leaf for leaf in leaves if leaf[0] < match.end() and leaf[1] > match.start()]
        # A citation may be fragmented over MathML text runs, but never reinterpret
        # an equation or function as a page number merely because it contains P.
        math = {id(n):n for leaf in affected for n in leaf[4] if n.tag=='math'}
        if any(not REFERENCE.fullmatch(n.text().strip()) and not re.fullmatch(r'[Pp]{1,2}\.?|\d+|[.\s]+',n.text()) for n in math.values()):
            continue
        for start,end,parent,index,ancestors,text in affected:
            left,right=max(start,match.start())-start,min(end,match.end())-start
            # Digits and punctuation are already upright in MathML.
            if parent.tag in {'mn','mo'}:continue
            if parent.attrs.get('data-math-role')=='abbreviation' and parent.attrs.get('mathvariant')=='normal':continue
            if parent.tag in {'mi','mtext'}:
                if re.fullmatch(r'[Pp]{1,2}\.?\s*\d*',parent.text()):
                    parent.tag='mtext';_mark(parent)
                continue
            edits.setdefault((id(parent),index),(parent,[]))[1].append((left,right))
    # Rebuild each parent's text children in one pass; indices refer to the input.
    parents = {id(parent):parent for parent,_ in edits.values()}
    for parent in parents.values():
        children=[]
        for index,child in enumerate(parent.children):
            edit=edits.get((id(parent),index))
            if edit is None:
                children.append(child);continue
            ranges=edit[1];cursor=0
            for left,right in ranges:
                children.append(child[cursor:left])
                tag='mtext' if parent.tag in {'math','mrow'} else 'span'
                part=Node(tag,children=[child[left:right]]);_mark(part);children.append(part)
                cursor=right
            children.append(child[cursor:])
        parent.children=children


def _mark(node):
    node.attrs['data-math-role']='abbreviation'
    node.attrs['mathvariant']='normal'
    classes=set(node.attrs.get('class','').split())-{'math-letter'}
    if classes:node.attrs['class']=' '.join(sorted(classes))
    else:node.attrs.pop('class',None)
