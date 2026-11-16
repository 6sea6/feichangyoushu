"""Repair grouped MathML scripts in maker input without changing symbol order."""
from .content_tree import Node, TreeParser

PAIRS={'(':')','[':']','{':'}','（':'）','［':'］','｛':'｝'}
LINEAR={'math','mrow','mstyle','mpadded','mphantom','mtd','msqrt','menclose'}


def normalize_math_groups(markup):
    """Make `(a+b)^2` one script base, rather than a script on `)` alone.

    Only exact balanced sibling fences inside MathML are regrouped. Correct
    powers, coordinates, unmatched fences and fixed-arity arguments stay put.
    """
    root=TreeParser(markup).root
    repaired=0
    def fence(node):
        return node.text().strip() if isinstance(node,Node) and node.tag=='mo' else ''
    def walk(node,in_math=False):
        nonlocal repaired
        if isinstance(node,str):return
        in_math=in_math or node.tag=='math'
        for child in node.children:walk(child,in_math)
        if not in_math or node.tag not in LINEAR:return
        index=0
        while index<len(node.children):
            script=node.children[index]
            if not isinstance(script,Node) or script.tag not in {'msup','msub','msubsup'} or not script.children:
                index+=1;continue
            closing=fence(script.children[0])
            if closing not in PAIRS.values():index+=1;continue
            stack=[closing];start=None
            for pos in range(index-1,-1,-1):
                token=fence(node.children[pos])
                if token in PAIRS.values():stack.append(token)
                elif token in PAIRS:
                    if PAIRS[token]!=stack[-1]:break
                    stack.pop()
                    if not stack:start=pos;break
            if start is None:index+=1;continue
            script.children[0]=Node('mrow',children=node.children[start:index]+[script.children[0]])
            node.children[start:index+1]=[script]
            repaired+=1;index=start+1
    walk(root)
    if not repaired:return markup
    from .content_tree import serialize_print_node
    return serialize_print_node(root)
