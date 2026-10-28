"""Editable Word exam layout; assets are transformed only in memory."""
import io
import re
from functools import lru_cache
from PIL import ImageFont
from docx import Document
from docx.shared import Mm, Pt, RGBColor
from docx.enum.text import WD_ALIGN_PARAGRAPH, WD_BREAK
from docx.enum.text import WD_TAB_ALIGNMENT
from docx.enum.table import WD_TABLE_ALIGNMENT
from docx.oxml import OxmlElement
from docx.oxml.ns import qn


@lru_cache(maxsize=2)
def _option_font(chinese):
    from .exports import _font_path
    return ImageFont.truetype(str(_font_path(not chinese)),84)


def _option_text_width(value):
    # Eight pixels per point keeps fractional 10.5 pt glyph advances accurate.
    return sum(_option_font(bool(re.search(r'[\u3400-\u9fff\u3000-\u303f\uff00-\uffef]',part))).getlength(part)/8
               for part in re.findall(r'[\u3400-\u9fff\u3000-\u303f\uff00-\uffef]+|[^\u3400-\u9fff\u3000-\u303f\uff00-\uffef]+',value))


def export_docx(questions, teacher, output_path, asset_dir, title):
    from .figure_layout import FIGURE_GAP_MM, FIGURE_TEXT_GAP_MM, FIGURE_VERTICAL_GAP_MM, FIGURE_BODY_GAP_MM, CAPTION_GAP_MM, resolve_print_size, graphic_option_columns, panel_grid_from_attrs
    from .exports import TreeParser, Node, SKIP, BLOCKS, _question_pages, _raster_image, _math_to_omml, _table_rows, _metadata, _group_options, _option_columns
    doc = Document()
    sec = doc.sections[0]
    sec.page_width, sec.page_height = Mm(210), Mm(297)
    sec.top_margin, sec.bottom_margin = Mm(16.5), Mm(15.5)
    sec.left_margin = sec.right_margin = Mm(17.5)
    sec.footer_distance = Mm(7)
    doc.settings.odd_and_even_pages_header_footer = True
    for name in ['Normal', 'Title', 'Heading 1', 'Heading 2']:
        style = doc.styles[name]
        style.font.name = 'Times New Roman'
        style.font.size = Pt(10.5)
        style.font.color.rgb = RGBColor(0, 0, 0)
        style._element.get_or_add_rPr().get_or_add_rFonts().set(qn('w:eastAsia'), '宋体')
        for border in list(style._element.xpath('./w:pPr/w:pBdr')):
            border.getparent().remove(border)
    normal = doc.styles['Normal'].paragraph_format
    normal.line_spacing = 1.2
    normal.space_after = Pt(3)
    for footer, align in [(sec.footer, WD_ALIGN_PARAGRAPH.LEFT), (sec.even_page_footer, WD_ALIGN_PARAGRAPH.RIGHT)]:
        p = footer.paragraphs[0]
        p.alignment = align
        fld = OxmlElement('w:fldSimple'); fld.set(qn('w:instr'), 'PAGE')
        r = OxmlElement('w:r'); t = OxmlElement('w:t'); t.text = '1'; r.append(t); fld.append(r); p._p.append(fld)
    p = doc.add_paragraph(title + (' 教师答案版' if teacher else ''))
    p.alignment = WD_ALIGN_PARAGRAPH.CENTER
    for r in p.runs: r.bold = True; r.font.size = Pt(16)
    if not teacher:
        doc.add_paragraph('姓名：____________　班级：____________　日期：____________')

    def text(p, value, upright=False, script=None, option=False):
        value = re.sub(r'[_＿]{3,}', '____________', value)
        # Fixed abbreviations and units have precedence over variable letters.
        for match in re.finditer(r'SAS|ASA|AAS|SSS|HL|cm|[A-Za-z]|[^A-Za-z]+', value):
            part = match.group()
            numeric_unit = part in {'m','s'} and bool(re.search(r'\d\s*$', value[:match.start()]))
            run = p.add_run(part)
            run.font.name = 'Times New Roman'
            run._element.get_or_add_rPr().get_or_add_rFonts().set(qn('w:eastAsia'), '宋体')
            run.font.size = Pt(10.5)
            option_label = option and match.start() == 0 and bool(re.match(r'[ABCD][.．、]', value))
            run.italic = bool(re.fullmatch('[A-Za-z]', part)) and not upright and not numeric_unit and not option_label
            if script: run.font.subscript = script == 'sub'; run.font.superscript = script == 'sup'

    def formula(p, node):
        def word_math(n):
            if isinstance(n,str): return n
            children=[word_math(c) for c in n.children]
            merged=[]; i=0
            while i<len(children):
                current=children[i]
                if isinstance(current,Node) and current.tag=='mo' and current.text().strip()=='{' and i+1<len(children) and isinstance(children[i+1],Node) and children[i+1].tag=='mtable':
                    merged.append(Node('mfenced',attrs={'open':'{','close':''},children=[children[i+1]])); i+=2
                else:
                    merged.append(current); i+=1
            return Node(n.tag,dict(n.attrs),merged)
        f = OxmlElement('m:oMath'); converted = _math_to_omml(word_math(node))
        if converted.tag == qn('m:e'):
            for c in list(converted): f.append(c)
        else: f.append(converted)
        for r in f.iter(qn('m:r')):
            content = ''.join(t.text or '' for t in r.findall(qn('m:t')))
            rp = r.find(qn('w:rPr'))
            if rp is None: rp = OxmlElement('w:rPr'); r.append(rp)
            fonts = OxmlElement('w:rFonts'); fonts.set(qn('w:ascii'), 'Times New Roman'); fonts.set(qn('w:hAnsi'), 'Times New Roman'); fonts.set(qn('w:eastAsia'), '宋体'); rp.append(fonts)
            if rp.find(qn('w:sz')) is None:
                sz = OxmlElement('w:sz'); sz.set(qn('w:val'), '21'); rp.append(sz)
            if re.fullmatch(r'\d+|cm|SAS|ASA|AAS|SSS|HL', content):
                mpr = r.find(qn('m:rPr'))
                if mpr is None: mpr = OxmlElement('m:rPr'); r.insert(0, mpr)
                sty = OxmlElement('m:sty'); sty.set(qn('m:val'), 'p'); mpr.append(sty)
        p._p.append(f)

    figure_rows=[]

    def picture(node, target, number, full=False, row=None, inline_figure=False):
        stream, (w,h) = _raster_image(node.attrs.get('src',''), asset_dir)
        if not full:
            label=node.attrs.get('data-print-label','')
            from .figure_layout import figure_caption
            caption=figure_caption(label,question_type(q),number)
        if not full and node.attrs.get('data-print-width-mm'):
            printed_width,_=resolve_print_size((w,h),question_type(q),node.attrs.get('data-print-role','diagram'),width_mm=float(node.attrs['data-print-width-mm']),panel_grid=panel_grid_from_attrs(node.attrs))
            scale=printed_width/w
        else:
            scale = min(148/w,200/h) if full else min(38/w,55/h)
        previous = target.paragraphs[-1] if target.paragraphs else None
        if previous is not None and (previous.text.strip() or previous._p.xpath('.//m:oMath')):
            previous.paragraph_format.keep_with_next=True
        picture_target=target
        if inline_figure and not full and caption:
            # Word may split a parent table cell between two paragraphs even
            # with keepNext. Bind only the picture/caption pair in one nested
            # row; the enclosing question row remains free to split.
            pair=target.add_table(rows=1,cols=1);pair.autofit=False
            pair.alignment=WD_TABLE_ALIGNMENT.CENTER
            pair.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
            picture_target=pair.cell(0,0)
            picture_target.width=Mm(w*scale);pair.columns[0].width=Mm(w*scale)
            margins=OxmlElement('w:tcMar')
            for side in ('top','left','bottom','right'):
                margin=OxmlElement('w:'+side);margin.set(qn('w:w'),'0');margin.set(qn('w:type'),'dxa');margins.append(margin)
            picture_target._tc.get_or_add_tcPr().append(margins)
            p=picture_target.paragraphs[0]
        else:
            p = row if row is not None else target.add_paragraph()
        p.alignment=WD_ALIGN_PARAGRAPH.CENTER
        shape = p.add_run().add_picture(stream,width=Mm(w*scale),height=Mm(h*scale))
        if full or inline_figure:
            p.alignment=WD_ALIGN_PARAGRAPH.LEFT if full else WD_ALIGN_PARAGRAPH.CENTER
            p.paragraph_format.line_spacing=1
            p.paragraph_format.keep_together=True
            p.paragraph_format.space_before=Pt(0)
            p.paragraph_format.space_after=Mm(CAPTION_GAP_MM if not full and caption else 0)
            if inline_figure and not full and caption:
                p.paragraph_format.keep_with_next=True
                cap=picture_target.add_paragraph();cap.alignment=WD_ALIGN_PARAGRAPH.CENTER
                text(cap,caption,True)
                for run in cap.runs:run.font.size=Pt(9)
                cap.paragraph_format.space_after=Pt(0)
            return p
        inline=shape._inline
        anchor=OxmlElement('wp:anchor')
        for key,value in {'distT':'0','distB':'0','distL':'0','distR':'0','simplePos':'0','relativeHeight':'0','behindDoc':'1','locked':'0','layoutInCell':'1','allowOverlap':'1'}.items(): anchor.set(key,value)
        pos=OxmlElement('wp:simplePos'); pos.set('x','0'); pos.set('y','0'); anchor.append(pos)
        ph=OxmlElement('wp:positionH'); ph.set('relativeFrom','column'); a=OxmlElement('wp:align'); a.text='center'; ph.append(a)
        anchor.append(ph)
        pv=OxmlElement('wp:positionV'); pv.set('relativeFrom','paragraph'); off=OxmlElement('wp:posOffset'); off.text='0'; pv.append(off); anchor.append(pv)
        for child in list(inline):
            anchor.append(child)
            if child.tag==qn('wp:extent'): anchor.append(OxmlElement('wp:wrapNone'))
        inline.getparent().replace(inline,anchor)
        if row is None:
            p._figures=[]
            p._captions=[]
            figure_rows.append(p)
        p._figures.append((anchor,w*scale,h*scale))
        p._captions.append(caption)
        p.paragraph_format.keep_together=True
        return p

    def source(markup, number, target=None, first=None, deferred=None, movable=None, inline_figures=False):
        target = target or doc
        available_mm=175
        if hasattr(target,'_tc') and target.width is not None:
            margins=target._tc.xpath('./w:tcPr/w:tcMar/w:left|./w:tcPr/w:tcMar/w:right')
            available_mm=max(15,target.width.mm-sum(int(m.get(qn('w:w'),'0'))*25.4/1440 for m in margins))
        state = [first]
        option_context = [False]
        def para():
            if state[0] is None: state[0]=target.add_paragraph()
            return state[0]
        def walk(n, upright=False, full=False):
            if isinstance(n,str):
                if n.strip() or state[0] is not None: text(para(),n,upright,option=option_context[0])
                return
            classes=set(n.attrs.get('class','').split())
            if n.tag in SKIP or classes & {'slide-head','lesson-label','slide-title','figure-caption'}: return
            if 'subquestion-label' in classes:
                text(para(),n.text()+'\u00a0',True)
                return
            if 'calculation-space' in classes:
                if not teacher:
                    from .answer_space import LINE_MM
                    lines=max(0,min(30,int(n.attrs.get('data-answer-lines',0))))
                    if lines:
                        state[0]=None; p=para(); p.add_run('\u00a0')
                        p.paragraph_format.line_spacing=Mm(lines*LINE_MM)
                        p.paragraph_format.space_before=Pt(0);p.paragraph_format.space_after=Pt(0)
                        p.paragraph_format.keep_with_next=False
                        state[0]=None
                return
            if 'figure-group' in classes:
                caption=next((child.text() for child in n.children if isinstance(child,Node) and 'figure-caption' in child.attrs.get('class','').split()),'')
                def annotate(child):
                    if not isinstance(child,Node):return
                    if child.tag=='img':
                        for key in ('data-print-width-mm','data-print-role','data-print-repeat','data-print-panel-rows','data-print-panel-columns'):
                            if key in n.attrs:child.attrs[key]=n.attrs[key]
                        child.attrs['data-print-label']=caption
                    for item in child.children:annotate(item)
                annotate(n)
            if 'source-panel' in classes: full=True
            if 'question-figure-panel' in classes:
                state[0]=None
                # The row owns this gap; inherited prose spacing must not add
                # another gap before Word/WPS's inline picture table.
                if not inline_figures:
                    previous=target._element.body[-1] if target is doc else target._tc[-1]
                    if previous.tag==qn('w:sectPr'):previous=previous.getprevious()
                    if previous is not None and previous.tag==qn('w:p'):
                        from docx.text.paragraph import Paragraph
                        Paragraph(previous,target).paragraph_format.space_after=Pt(0)
                lines=[child for child in n.children if isinstance(child,Node) and 'print-figure-line' in child.attrs.get('class','').split()]
                for row_index,line in enumerate(lines):
                    groups=[child for child in line.children if isinstance(child,Node)]
                    images=[]
                    for group in groups:
                        image=next(child for child in group.children if isinstance(child,Node) and child.tag=='img')
                        stream,(w,h)=_raster_image(image.attrs['src'],asset_dir)
                        nominal,_=resolve_print_size((w,h),question_type(q),group.attrs.get('data-print-role','diagram'),width_mm=float(group.attrs.get('data-print-width-mm',40)),panel_grid=panel_grid_from_attrs(group.attrs))
                        scale=nominal/w
                        images.append((stream,w*scale,h*scale,nominal))
                    tallest=max(h for _,_,h,_ in images)
                    table=target.add_table(rows=1,cols=len(groups));table.autofit=False
                    table.alignment=WD_TABLE_ALIGNMENT.CENTER if short_type else WD_TABLE_ALIGNMENT.RIGHT
                    table.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
                    for index,(group,(stream,w,h,nominal)) in enumerate(zip(groups,images)):
                        cell=table.cell(0,index)
                        cell.width=Mm(nominal+(FIGURE_GAP_MM if index<len(groups)-1 else 0));table.columns[index].width=cell.width
                        margins=OxmlElement('w:tcMar')
                        for side in ('top','left','bottom','right'):
                            margin=OxmlElement('w:'+side)
                            value=FIGURE_GAP_MM if side=='right' and index<len(groups)-1 else 0
                            margin.set(qn('w:w'),str(round(Mm(value).twips)));margin.set(qn('w:type'),'dxa');margins.append(margin)
                        cell._tc.get_or_add_tcPr().append(margins)
                        p=cell.paragraphs[0];p.alignment=WD_ALIGN_PARAGRAPH.CENTER
                        p.paragraph_format.line_spacing=1
                        before=(tallest-h)/2+(FIGURE_BODY_GAP_MM if row_index==0 and not inline_figures else 0)
                        p.paragraph_format.space_before=Mm(before)
                        p.paragraph_format.space_after=Mm((tallest-h)/2)
                        p.add_run().add_picture(stream,width=Mm(w),height=Mm(h))
                        caption=next((c.text() for c in group.children if isinstance(c,Node) and 'figure-caption' in c.attrs.get('class','').split()),'')
                        if caption:
                            p.paragraph_format.space_after=Mm((tallest-h)/2+CAPTION_GAP_MM)
                            p.paragraph_format.keep_with_next=True
                            cap=cell.add_paragraph();cap.alignment=WD_ALIGN_PARAGRAPH.CENTER;text(cap,caption,True)
                            cap.paragraph_format.space_before=Pt(0);cap.paragraph_format.space_after=Pt(0)
                            for run in cap.runs:run.font.size=Pt(9)
                    if row_index<len(lines)-1:
                        spacer=target.add_paragraph();spacer.paragraph_format.line_spacing=Mm(FIGURE_VERTICAL_GAP_MM)
                        spacer.paragraph_format.space_before=Pt(0);spacer.paragraph_format.space_after=Pt(0)
                attribution=next((c.text() for c in n.children if isinstance(c,Node) and 'question-figure-caption' in c.attrs.get('class','').split()),'')
                if attribution:
                    cap=target.add_paragraph();cap.alignment=WD_ALIGN_PARAGRAPH.CENTER;text(cap,attribution,True)
                    cap.paragraph_format.space_before=Mm(CAPTION_GAP_MM);cap.paragraph_format.space_after=Mm(FIGURE_VERTICAL_GAP_MM)
                    for run in cap.runs:run.font.size=Pt(9)
                # Required cell-ending paragraphs must not become full blank lines.
                if hasattr(target,'_tc'):
                    for p in target.paragraphs:
                        if not p.text.strip() and not p._p.xpath('.//w:drawing|.//m:oMath'):
                            p.paragraph_format.line_spacing=Pt(1);p.paragraph_format.space_before=Pt(0);p.paragraph_format.space_after=Pt(0)
                return
            if classes & {'print-layout-right','print-layout-side'}:
                short_side='print-layout-side' in classes
                state[0]=None
                parts=[child for child in n.children if isinstance(child,Node)]
                figures=[child for child in parts if set(child.attrs.get('class','').split()) & {'figure-group','side-figure-panel'}]
                width=max((float(child.attrs.get('data-print-width-mm','40')) for child in figures),default=40)
                table=target.add_table(rows=1,cols=2);table.autofit=False
                left,right=table.rows[0].cells
                left.width=Mm(175-width);right.width=Mm(width)
                table.columns[0].width=left.width;table.columns[1].width=right.width
                for cell in (left,right):
                    margins=OxmlElement('w:tcMar')
                    for side in ('top','left','bottom','right'):
                        margin=OxmlElement('w:'+side);value=FIGURE_TEXT_GAP_MM if cell is left and side=='right' else 0
                        margin.set(qn('w:w'),str(round(Mm(value).twips)));margin.set(qn('w:type'),'dxa');margins.append(margin)
                    cell._tc.get_or_add_tcPr().append(margins)
                if not short_side:table.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
                lead=left.paragraphs[0]
                if n.attrs.get('data-print-side')!='options' and first is not None and first._p.getparent() is getattr(target._element,'body',target._element):
                    lead._p.addprevious(first._p);lead._p.getparent().remove(lead._p);lead=first
                for child in parts:
                    if child in figures:
                        source(child,number,target=right,inline_figures=True)
                    else:
                        source(child,number,target=left,first=lead);lead=None
                for cell in (left,right):
                    while len(cell.paragraphs)>1 and not cell.paragraphs[0].text and not cell.paragraphs[0]._p.xpath('.//w:drawing|.//m:oMath'):
                        empty=cell.paragraphs[0]._p;empty.getparent().remove(empty)
                    for paragraph in cell.paragraphs:
                        if not paragraph.text.strip() and not paragraph._p.xpath('.//w:drawing|.//m:oMath'):
                            paragraph.paragraph_format.line_spacing=Pt(1);paragraph.paragraph_format.space_after=Pt(0)
                if short_side:
                    for paragraph in left.paragraphs:
                        paragraph.paragraph_format.keep_with_next=False
                        paragraph.paragraph_format.keep_together=False
                return
            if 'side-figure-panel' in classes:
                from .answer_space import figure_rows_mm
                groups=[child for child in n.children if isinstance(child,Node) and 'figure-group' in child.attrs.get('class','').split()]
                sizes=[(float(group.attrs.get('data-print-width-mm',38)),0) for group in groups]
                offset=0
                for sizes_row in figure_rows_mm(sizes,float(n.attrs['data-print-width-mm'])):
                    table=target.add_table(rows=1,cols=len(sizes_row));table.autofit=False
                    table.alignment=WD_TABLE_ALIGNMENT.RIGHT
                    table.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
                    for index,(width,_) in enumerate(sizes_row):
                        group=groups[offset+index]
                        cell=table.cell(0,index)
                        cell.width=Mm(width+(FIGURE_GAP_MM if index<len(sizes_row)-1 else 0))
                        table.columns[index].width=cell.width
                        margins=OxmlElement('w:tcMar')
                        for side in ('top','left','bottom','right'):
                            margin=OxmlElement('w:'+side);margin.set(qn('w:w'),'0');margin.set(qn('w:type'),'dxa');margins.append(margin)
                        cell._tc.get_or_add_tcPr().append(margins)
                        source(group,number,target=cell,inline_figures=True)
                        while len(cell.paragraphs)>1 and not cell.paragraphs[0].text and not cell.paragraphs[0]._p.xpath('.//w:drawing|.//m:oMath'):
                            empty=cell.paragraphs[0]._p;empty.getparent().remove(empty)
                    offset+=len(sizes_row)
                return
            columns=next((int(c[-1]) for c in classes if c in {'cols2','cols3','cols4'}),1)
            if 'graphic-options' in classes or 'calculation-items' in classes or ('subitems' in classes and columns>1):
                state[0]=None
                children=[child for child in n.children if isinstance(child,Node)]
                if not children:return
                if 'graphic-options' in classes:
                    widths=[float(child.attrs.get('data-print-width-mm','22')) for child in children]
                    columns=len(children) if 'shared-figure-row' in classes else int(n.attrs.get('data-print-columns',graphic_option_columns(widths)))
                def images(node):
                    if not isinstance(node,Node):return []
                    return ([node] if node.tag=='img' else [])+[image for item in node.children for image in images(item)]
                image_heights=[]
                if 'graphic-options' in classes:
                    for child in children:
                        desired=float(child.attrs.get('data-print-width-mm','22'))
                        heights=[]
                        for image in images(child):
                            _,(width,height)=_raster_image(image.attrs.get('src',''),asset_dir)
                            room=desired if 'shared-figure-row' in classes else 175/columns-4
                            heights.append(height*min(desired/width,room/width))
                        image_heights.append(max(heights,default=0))
                table=target.add_table(rows=(len(children)+columns-1)//columns,cols=columns)
                table.autofit=False
                cell_widths=[available_mm/columns]*columns
                if 'shared-figure-row' in classes:
                    extra=(175-sum(width+4 for width in widths))/columns
                    cell_widths=[width+4+extra for width in widths]
                for column,width in zip(table.columns,cell_widths):column.width=Mm(width)
                for row in table.rows:
                    for cell,width in zip(row.cells,cell_widths):cell.width=Mm(width)
                    row._tr.get_or_add_trPr().append(OxmlElement('w:cantSplit'))
                for index,child in enumerate(children):
                    cell=table.cell(index//columns,index%columns)
                    if 'graphic-options' in classes:
                        for image in images(child):
                            stream,(width,height)=_raster_image(image.attrs.get('src',''),asset_dir)
                            desired=float(child.attrs.get('data-print-width-mm','22'))
                            scale=min(desired/width,(cell_widths[index%columns]-4)/width)
                            p=cell.paragraphs[0];p.alignment=WD_ALIGN_PARAGRAPH.CENTER
                            row_start=index//columns*columns
                            # Exact line heights crop the top of inline images
                            # in WPS (circles and labels such as A/N). Let Word
                            # include the full image ascent. Distribute spare
                            # height around short diagrams, keeping centers
                            # aligned and the captions on a common baseline.
                            p.paragraph_format.line_spacing=1.0
                            spare=max(image_heights[row_start:row_start+columns])-height*scale
                            p.paragraph_format.space_before=Pt(spare/2*72/25.4)
                            p.paragraph_format.space_after=Pt(spare/2*72/25.4)
                            p.add_run().add_picture(stream,width=Mm(width*scale),height=Mm(height*scale))
                            p.paragraph_format.keep_with_next=True
                        for caption in child.children:
                            if isinstance(caption,Node) and 'figure-caption' in caption.attrs.get('class','').split():
                                p=cell.add_paragraph();p.alignment=WD_ALIGN_PARAGRAPH.CENTER
                                text(p,caption.text(),True)
                    else:
                        source(child,number,target=cell,first=cell.paragraphs[0])
                return
            if n.tag=='img':
                state[0]=None
                if deferred is not None and (movable is None or id(n) in movable): deferred.append(n)
                else: picture(n,target,number,full,inline_figure=inline_figures)
                return
            if n.tag=='table':
                state[0]=None
                rows=_table_rows(n)
                if rows:
                    cols=max(sum(max(1,int(cell.attrs.get('colspan',1))) for cell in row) for row in rows)
                    table=target.add_table(rows=len(rows),cols=cols); table.style='Table Grid'
                    for ri,row in enumerate(rows):
                        ci=0
                        for cell in row:
                            span=max(1,int(cell.attrs.get('colspan',1)))
                            destination=table.cell(ri,ci)
                            if span>1:destination=destination.merge(table.cell(ri,min(cols-1,ci+span-1)))
                            source(cell,number,target=destination,first=destination.paragraphs[0]);ci+=span
                return
            if n.tag=='math': formula(para(),n); return
            if n.tag in {'sub','sup'}: text(para(),n.text(),upright,n.tag); return
            if 'blank' in classes:
                width=max(16,min(175,float(n.attrs.get('data-blank-width-mm',22.2))))*72/25.4
                count=max(1,round(width/2.625))
                p=para();run=p.add_run('\u00a0'*count)
                run.font.name='Times New Roman';run.font.size=Pt(10.5);run.font.underline=True
                spacing=OxmlElement('w:spacing');spacing.set(qn('w:val'),str(round((width/count-2.625)*20)))
                run._element.get_or_add_rPr().append(spacing)
                return
            if 'fraction' in classes:
                from .exports import _html_to_math
                items=[c for c in n.children if isinstance(c,Node)]
                if len(items)>=2: formula(para(),Node('math',children=[Node('mfrac',children=[_html_to_math(items[0]),_html_to_math(items[1])])]))
                return
            if 'options' in classes:
                preceding=target.paragraphs[-1] if target.paragraphs else None
                if preceding is not None and (preceding.text.strip() or preceding._p.xpath('.//m:oMath')):
                    preceding.paragraph_format.keep_with_next=True
                state[0]=None; p=para()
                for mm in (44,88,132): p.paragraph_format.tab_stops.add_tab_stop(Mm(mm))
                choices=[c for c in n.children if isinstance(c,Node)]
                columns=_option_columns(choices,available_mm*72/25.4,_option_text_width,classes=classes)
                p.paragraph_format.tab_stops.clear_all()
                for k in range(1,columns): p.paragraph_format.tab_stops.add_tab_stop(Mm(available_mm*k/columns))
                for i,c in enumerate(choices):
                    if i and i % columns == 0:
                        state[0]=None; p=para()
                        for k in range(1,columns): p.paragraph_format.tab_stops.add_tab_stop(Mm(available_mm*k/columns))
                    elif i: p.add_run('\t')
                    def inline(n):
                        if isinstance(n,str): return n
                        return Node('span' if n.tag in BLOCKS else n.tag,n.attrs,[inline(ch) for ch in n.children])
                    option_context[0]=True
                    for child in c.children: walk(inline(child), True if 'item-label' in c.attrs.get('class','') else False,full)
                    option_context[0]=False
                    state[0]=p
                    p.paragraph_format.keep_together=True
                    p.paragraph_format.keep_with_next=i < len(choices)-1
                state[0]=None; return
            if n.tag in {'br','hr'}: state[0]=None; return
            block=n.tag in BLOCKS
            if block and state[0] is not first: state[0]=None
            upright = upright or bool(classes & {'unit','upright','option-label','item-label'}) or n.attrs.get('mathvariant')=='normal'
            for c in n.children: walk(c,upright,full)
            if block: state[0]=None
        walk(_group_options(markup if isinstance(markup,Node) else TreeParser(markup).root))

    for number,q in enumerate(questions,1):
        question_target=doc
        from .question_types import question_type
        short_type=question_type(q) in {'选择题','填空题'}
        pages=list(_question_pages(q))
        # A solution may span imported slides. Gather only independent diagrams,
        # leaving prose, option graphics and original full panels in source order.
        body_text=''.join(TreeParser(s).root.text() for _,s in pages)
        grouped=(not short_type and (
            question_type(q) in {'解答题','综合题'} or
            bool(re.search(r'[（(]\s*[1-9]\s*[）)]',body_text)) or len(pages)>1))
        deferred=[] if grouped else None
        start_paragraph=len(question_target.paragraphs)
        first=question_target.add_paragraph()
        first.paragraph_format.space_before=Pt(8)
        first.paragraph_format.keep_with_next=True
        text(first,f'{number}. ',True)
        if q.get('score') is not None: text(first,f'（{float(q["score"]):g}分）',True)
        previous_prefixes=set()
        seen_images=set()
        for i,(_,s) in enumerate(pages):
            tree=_group_options(TreeParser(s).root)
            # A recovered slide number can be a standalone MathML token.
            # Remove only a matching source number before a prose prompt.
            source_number=re.search(r'-q(\d+)$',str(q.get('source_question_id','')))
            if i==0 and source_number:
                def trim_source_number(node):
                    if node.tag=='p' and 'transcribed-line' in node.attrs.get('class','').split():
                        children=node.children
                        if len(children)>1 and isinstance(children[0],Node) and children[0].tag=='math' and children[0].text().strip()==source_number[1] and isinstance(children[1],str) and re.match(r'\s*(?:若|已知|如图|在|计算|解|下列|某|一个|求)',children[1]):
                            del children[0]
                        return True
                    return any(trim_source_number(c) for c in node.children if isinstance(c,Node))
                trim_source_number(tree)
            this_prefixes=set()
            this_images=set()
            leading=[True]
            def prune(n):
                kept=[]
                for child in n.children:
                    if isinstance(child,str):
                        kept.append(child); continue
                    classes=set(child.attrs.get('class','').split())
                    if classes & {'slide-head','lesson-label','slide-title'}:
                        kept.append(child); continue
                    if child.tag=='img':
                        src=child.attrs.get('src','')
                        this_images.add(src)
                        if i and src in seen_images: continue
                    if child.tag=='p' and child.text().strip():
                        if grouped and re.fullmatch(r'在(?:上一页|本题)(?:给定)?的条件下[：:]?',child.text().strip()):
                            continue
                        key=re.sub(r'\s+','',child.text())
                        if leading[0]:
                            this_prefixes.add(key)
                            if i and key in previous_prefixes: continue
                        leading[0]=False
                    prune(child)
                    kept.append(child)
                n.children=kept
            prune(tree)
            previous_prefixes.update(this_prefixes)
            seen_images.update(this_images)
            movable=set()
            def collect(n, protected=False):
                if isinstance(n,str): return
                classes=set(n.attrs.get('class','').split())
                protected=protected or n.tag=='table' or bool(classes & {'options','source-panel','print-layout-right','print-layout-side','question-figure-panel'})
                # Text-bearing paragraphs can contain an image in a sentence;
                # their descendants must remain in that sentence.
                if n.tag=='p' and n.text().strip(): protected=True
                if any((isinstance(child,str) and child.strip()) or
                       (isinstance(child,Node) and child.tag not in BLOCKS | {'img'} and child.text().strip())
                       for child in n.children):
                    protected=True
                if n.tag=='img' and not protected: movable.add(id(n))
                for child in n.children: collect(child,protected)
            if grouped: collect(tree)
            source(tree,number,target=question_target,first=first if i==0 else None,deferred=deferred,
                   movable=movable if grouped else None)
        if grouped:
            body_paragraphs=doc.paragraphs[start_paragraph:]
            # Keep compact prompts and their subquestions together. Longer
            # solutions remain free to break between paragraphs.
            if len(body_text)<=650 and len(body_paragraphs)<=12:
                for paragraph in body_paragraphs[:-1]:
                    paragraph.paragraph_format.keep_with_next=True
            emitted=set();figure_row=None;row_width=0
            for node in deferred:
                src=node.attrs.get('src','')
                key=(src,node.attrs.get('data-print-label',''))
                if key in emitted and node.attrs.get('data-print-repeat')!='true': continue
                emitted.add(key)
                width=float(node.attrs.get('data-print-width-mm','63.75'))
                if figure_row is None or row_width+FIGURE_GAP_MM+width>175:
                    figure_row=picture(node,doc,number);row_width=width
                else:
                    picture(node,doc,number,row=figure_row);row_width+=FIGURE_GAP_MM+width
        if short_type:
            # Short questions flow across pages, independent of their shared
            # diagram row. Never reserve a whole batch of prompts on one page.
            for paragraph in question_target.paragraphs[start_paragraph:]:
                paragraph.paragraph_format.keep_with_next=False
                if not paragraph._p.xpath('.//w:drawing'):
                    paragraph.paragraph_format.keep_together=False
        if teacher:
            if _metadata(q): doc.add_paragraph(_metadata(q))
            if q.get('answer_reviewed') is True and q.get('answer_html'):
                doc.add_paragraph('参考答案'); source(q['answer_html'],number)
        else:
            lines=max(0,min(100,int(q.get('answer_space',0))))
            if lines:
                # The final question block can be a right-layout or option
                # table. doc.paragraphs excludes table cells; using its last
                # item would accidentally chain the previous question to this
                # table and cause large blank pages in Word/WPS.
                from docx.text.paragraph import Paragraph
                last=next((child for child in reversed(doc._element.body) if child.tag!=qn('w:sectPr')),None)
                if last is not None and last.tag==qn('w:p'):
                    Paragraph(last,doc).paragraph_format.keep_with_next=True
                elif last is not None and last.tag==qn('w:tbl'):
                    rows=last.findall(qn('w:tr'))
                    if rows:
                        for cell in rows[-1].findall(qn('w:tc')):
                            paragraphs=cell.findall(qn('w:p'))
                            if paragraphs: Paragraph(paragraphs[-1],doc).paragraph_format.keep_with_next=True
            for index in range(lines):
                blank=doc.add_paragraph(' ')
                from .answer_space import LINE_MM
                blank.paragraph_format.line_spacing=Mm(LINE_MM)
                blank.paragraph_format.space_before=Pt(0)
                blank.paragraph_format.space_after=Pt(0)
                blank.paragraph_format.keep_with_next=index<lines-1
        last=next((child for child in reversed(doc._element.body) if child.tag!=qn('w:sectPr')),None)
        if last is not None and last.tag==qn('w:tbl'):
            # WPS joins adjacent tables, including successive solution diagrams,
            # into one pagination unit. Separate every question-ending table.
            separator=doc.add_paragraph()
            separator.paragraph_format.keep_with_next=False
            separator.paragraph_format.space_before=Pt(0)
            separator.paragraph_format.space_after=Pt(0)
            separator.paragraph_format.line_spacing=Pt(1)
    for p in figure_rows:
        # Figure anchors have no inline height. Reserve exactly their tallest
        # extent, then center each image vertically. Whole-question diagrams
        # align to the right edge, including each row of a multi-diagram group.
        figures=p._figures
        captions=p._captions
        if getattr(p,'_reverse_figures',False):captions=list(reversed(captions))
        figures=list(reversed(figures)) if getattr(p,'_reverse_figures',False) else figures
        height=max(h for _,_,h in figures)
        width=sum(w for _,w,_ in figures)+FIGURE_GAP_MM*(len(figures)-1)
        x=175-width
        from docx.text.paragraph import Paragraph
        caption_paragraph=None
        if any(captions):
            caption_element=OxmlElement('w:p');p._p.addnext(caption_element)
            caption_paragraph=Paragraph(caption_element,p._parent)
            caption_paragraph.paragraph_format.keep_with_next=p.paragraph_format.keep_with_next
            caption_paragraph.paragraph_format.keep_together=True
            caption_paragraph.paragraph_format.space_after=Mm(FIGURE_VERTICAL_GAP_MM)
            p.paragraph_format.keep_with_next=True
        # WPS places the next text line below its font baseline; compensate
        # by 5 pt so visible ink has equal clearance above and below the row.
        p.alignment=WD_ALIGN_PARAGRAPH.LEFT
        for (anchor,w,h),caption in zip(figures,captions):
            ph=anchor.find(qn('wp:positionH'))
            for child in list(ph): ph.remove(child)
            off=OxmlElement('wp:posOffset'); off.text=str(int(Mm(x))); ph.append(off)
            anchor.find(qn('wp:positionV')).find(qn('wp:posOffset')).text=str(int(Mm((height-h)/2)+Pt(1)))
            if caption_paragraph is not None and caption:
                caption_paragraph.paragraph_format.tab_stops.add_tab_stop(Mm(x+w/2),WD_TAB_ALIGNMENT.CENTER)
                caption_paragraph.add_run('\t');text(caption_paragraph,caption,True)
            x+=w+FIGURE_GAP_MM
        if caption_paragraph is not None:
            for run in caption_paragraph.runs:run.font.size=Pt(9)
        p.paragraph_format.line_spacing=Pt(height*72/25.4+2)
        p.paragraph_format.space_before=Mm(FIGURE_BODY_GAP_MM)
        p.paragraph_format.space_after=Mm(CAPTION_GAP_MM if caption_paragraph is not None else FIGURE_VERTICAL_GAP_MM)
        previous=p._p.getprevious(); following=p._p.getnext()
        if previous is not None and previous.tag==qn('w:p'):
            Paragraph(previous,p._parent).paragraph_format.space_after=Pt(0)
        if following is not None and following.tag==qn('w:p'):
            Paragraph(following,p._parent).paragraph_format.space_before=Pt(0)
    doc.save(str(output_path))


