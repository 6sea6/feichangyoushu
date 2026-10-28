"""Render common teacher LaTeX delimiters as offline MathML."""
import re
from bs4 import BeautifulSoup

FORMULA=re.compile(r'\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\$([^$\n]+?)\$|\\\(([\s\S]+?)\\\)')

def render_formulas(markup):
    from latex2mathml.converter import convert
    soup=BeautifulSoup(markup or '', 'html.parser');warnings=[];sources=[]
    for node in list(soup.find_all(string=True)):
        if any(parent.name in ('math','script','style','annotation') for parent in node.parents):continue
        text=str(node);matches=list(FORMULA.finditer(text))
        if not matches:continue
        pieces=[];offset=0
        for match in matches:
            if match.start()>offset:pieces.append(text[offset:match.start()])
            formula=next(group for group in match.groups() if group is not None);sources.append(formula)
            try:pieces.append(BeautifulSoup(convert(formula,display='block' if match.group(1) is not None or match.group(2) is not None else 'inline'),'html.parser'))
            except Exception:
                pieces.append(match.group(0));warnings.append('公式未能自动转换，请人工校对：'+formula[:120])
            offset=match.end()
        if offset<len(text):pieces.append(text[offset:])
        for piece in pieces:node.insert_before(piece)
        node.extract()
    return str(soup),warnings,sources
