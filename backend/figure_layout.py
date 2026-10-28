"""Shared physical figure defaults and rows for consecutive short questions."""
import copy
import math
import re
from .exports import Node, TreeParser
from .print_content import serialize_print_node
from .question_types import question_type

FIGURE_GAP_MM=4
FIGURE_TEXT_GAP_MM=3
FIGURE_VERTICAL_GAP_MM=2
FIGURE_BODY_GAP_MM=1
CAPTION_GAP_MM=1
MIN_TEXT_WIDTH_MM=90
SOLUTION_TEXT_WIDTH_MM=120
FIGURE_LEVELS=('simple','standard','complex')
FIGURE_REFERENCE_MM={
    'short':dict(zip(FIGURE_LEVELS,(30,34,38))),
    'solution':dict(zip(FIGURE_LEVELS,(36,40,44))),
}


def panel_grid_from_attrs(attrs):
    try:
        rows=int(attrs.get('data-print-panel-rows',0));columns=int(attrs.get('data-print-panel-columns',0))
        return {'rows':rows,'columns':columns} if 1<=rows<=16 and 1<=columns<=16 else None
    except (TypeError,ValueError):return None


def figure_height_limit(role,panel_grid=None):
    if role=='composite' and panel_grid:return min(235,55*panel_grid['rows'])
    return 100 if role in {'grid','composite','flowchart'} else 55


def graphic_option_columns(widths,available_mm=175):
    # Reserve the same 4mm horizontal room per cell as Word's native tables.
    return next((count for count in (4,2,1) if max(widths,default=0)+4<=available_mm/count),1)


def resolve_print_size(pixel_size,kind='解答题',role='diagram',complexity=None,width_mm=None,panel_grid=None):
    """Resolve paper geometry once; no raster edits or layout-based shrinking."""
    w,h=map(float,pixel_size)
    if not all(math.isfinite(v) and v>0 for v in (w,h)):raise ValueError('题图尺寸无效')
    level=complexity if complexity is not None else ('complex' if role=='grid' else 'standard')
    if level not in FIGURE_LEVELS:raise ValueError('题图复杂程度无效')
    if width_mm is not None:
        if not math.isfinite(float(width_mm)) or float(width_mm)<=0:raise ValueError('题图宽度无效')
        scale=float(width_mm)/w
    else:
        group='short' if kind in {'选择题','填空题'} else 'solution'
        if role=='composite' and panel_grid:
            reference=max(w/panel_grid['columns'],h/panel_grid['rows'])
        else:reference=min(w,h) if role in {'composite','flowchart'} else max(w,h)
        scale=FIGURE_REFERENCE_MM[group][level]/reference
    scale=min(scale,175/w,figure_height_limit(role,panel_grid)/h)
    return round(w*scale,6),round(h*scale,6)


def figure_size_from_source(src,asset_dir,kind,role='diagram',complexity=None,width_mm=None,panel_grid=None):
    from .exports import _raster_image
    try:
        _,size=_raster_image(src,asset_dir)
    except (OSError,ValueError):
        # Structural preparation can precede asset availability. Actual exports
        # still resolve the source and report a missing/invalid image normally.
        width=float(width_mm) if width_mm is not None else default_width(kind,role,complexity)
        return width,None
    return resolve_print_size(size,kind,role,complexity,width_mm,panel_grid)


def layout_question_figures(pages, question, asset_dir, number):
    """Plan independent same-question diagrams before either renderer runs.

    Identity and source filenames play no part in choosing the layout. Unknown
    text geometry falls back to full-width rows without squeezing the artwork.
    """
    from .answer_space import _image_sizes, figure_rows_mm, text_height_mm
    from .exports import Node
    def classes(node):
        return set(node.attrs.get('class','').split()) if isinstance(node,Node) else set()
    for page in pages:
        tree=TreeParser(page['html']).root
        def wrap_loose(node, protected=False):
            protected=protected or node.tag in {'table','math','p'} or bool(classes(node)&{'options','graphic-options','source-panel','figure-group'})
            for index,child in enumerate(node.children):
                if not isinstance(child,Node):continue
                if child.tag=='img' and not protected and 'source-panel' not in classes(child):
                    node.children[index]=Node('div',{'class':'figure-group',
                        'data-print-width-mm':child.attrs.get('data-print-width-mm',str(default_width(question_type(question)))),
                        'data-print-role':child.attrs.get('data-print-role','diagram')},[child])
                else:wrap_loose(child,protected)
        wrap_loose(tree)
        figures=[]; unsafe=[]
        def inspect(node, protected=False):
            if not isinstance(node,Node):return
            protected=protected or node.tag in {'table','math','p'} or bool(classes(node)&{'options','graphic-options','source-panel'})
            if 'figure-group' in classes(node):
                (unsafe if protected else figures).append(node)
                return
            for child in node.children:inspect(child,protected)
        inspect(tree)
        if len(figures)<2 or unsafe:continue
        # Remove only independent diagrams and their old layout wrappers.
        def detach(node):
            children=[]
            for child in node.children:
                if child in figures:continue
                if isinstance(child,Node):
                    detach(child)
                    if classes(child)&{'print-figures','print-layout-right','print-layout-side','print-text'}:
                        children.extend(child.children);continue
                children.append(child)
            node.children=children
        detach(tree)
        try:
            sizes=[_image_sizes(f,asset_dir)[0] for f in figures]
        except (OSError,ValueError,TypeError,IndexError,ZeroDivisionError):
            continue
        plan=question.get('print_layout') or {}
        flow=plan.get('figure_flow','auto')
        def rows(width):return figure_rows_mm(sizes,width)
        def height(grouped):
            return sum(max(h for _,h in row) for row in grouped)+FIGURE_VERTICAL_GAP_MM*(len(grouped)-1)
        try:full_rows=rows(175)
        except ValueError:continue
        full_text=text_height_mm(tree,175)
        candidates=[]
        limit=175-MIN_TEXT_WIDTH_MM-FIGURE_TEXT_GAP_MM
        options=next((n for n in tree.children if isinstance(n,Node) and 'options' in classes(n)),None)
        # Candidate panel widths are the widths of real consecutive image rows.
        widths={sum(w for w,_ in sizes[a:b])+FIGURE_GAP_MM*(b-a-1)
                for a in range(len(sizes)) for b in range(a+1,min(len(sizes),a+4)+1)}
        if flow!='row' and plan.get('layout','auto') not in {'bottom','text'}:
            for width in sorted(w for w in widths if max(s[0] for s in sizes)<=w<=limit):
                grouped=rows(width)
                for mode in ('question','options'):
                    if mode=='options' and options is None:continue
                    if flow=='question-right' and mode!='question':continue
                    if flow=='options-right' and mode!='options':continue
                    body=options if mode=='options' else tree
                    prose=text_height_mm(body,175-width-FIGURE_TEXT_GAP_MM)
                    lead=text_height_mm(Node('root',children=[n for n in tree.children if n is not options]),175) if mode=='options' else 0
                    if prose is not None and lead is not None:
                        image_height=height(grouped)
                        waste=(max(prose,image_height)*(175-FIGURE_TEXT_GAP_MM)
                               -prose*(175-width-FIGURE_TEXT_GAP_MM)-image_height*width)
                        candidates.append((lead+max(prose,image_height),width,mode,grouped,waste))
        # Solutions keep their diagrams in the minimum number of full-width
        # rows by default. A narrow side column must not introduce extra rows.
        # Explicit author layout hints can still request a wrapping side panel.
        solution_rows=(question_type(question) in {'解答题','综合题'} and
                       flow=='auto' and plan.get('layout','auto')=='auto')
        if solution_rows:
            candidates=[candidate for candidate in candidates if len(candidate[3])==len(full_rows)]
        # Short-question prose may benefit from a narrow, taller diagram panel.
        # Compare height and unused column area within the admissible layouts.
        best=min(candidates,key=lambda c:(round(c[0],6),round(c[4],6),len(c[3]),c[1],c[2]!='question')) if candidates else None
        side=best is not None and (flow in {'question-right','options-right'} or plan.get('layout')=='right' or
                                   (full_text is not None and best[0]<=full_text+height(full_rows)+FIGURE_VERTICAL_GAP_MM))
        grouped=best[3] if side else full_rows
        width=best[1] if side else 175
        # Remove generated attribution from individual pictures. Original labels
        # remain under their image; short questions get one group attribution.
        for figure in figures:
            for caption in list(figure.children):
                if isinstance(caption,Node) and 'figure-caption' in classes(caption):
                    label=re.sub(r'^第\s*\d+\s*题(?:\s*[·・]\s*)?','',caption.text()).strip()
                    if label:caption.children=[label]
                    else:figure.children.remove(caption)
        lines=[];offset=0
        for row in grouped:
            lines.append(Node('div',{'class':'print-figure-line','data-print-width-mm':str(sum(w for w,_ in row)+FIGURE_GAP_MM*(len(row)-1))},figures[offset:offset+len(row)]))
            offset+=len(row)
        if question_type(question) in {'选择题','填空题'}:
            lines.append(Node('div',{'class':'figure-caption question-figure-caption'},[f'第{number}题']))
        panel=Node('div',{'class':'print-figures question-figure-panel'+(' side-figure-panel' if side else ''),
                          'data-print-width-mm':str(width)},lines)
        if side:
            mode=best[2]
            text=Node('div',{'class':'print-text'},[options] if mode=='options' else tree.children)
            layout=Node('div',{'class':'print-layout-side','data-print-side':mode},[text,panel])
            if mode=='options':tree.children=[layout if n is options else n for n in tree.children]
            else:tree.children=[layout]
        else:tree.children.append(panel)
        page['html']=serialize_print_node(tree)


def layout_solution_text_priority(pages,question,asset_dir,number):
    """Use the top-right only when it changes no natural prose line."""
    if question_type(question) not in {'解答题','综合题'}:return
    from .answer_space import _image_sizes,figure_rows_mm,natural_text_widths_mm,_character_width
    def classes(n):return set(n.attrs.get('class','').split()) if isinstance(n,Node) else set()
    hints=question.get('print_layout') or {}
    for page in pages:
        tree=TreeParser(page['html']).root;figures=[];unsafe=[]
        def inspect(n,protected=False):
            if not isinstance(n,Node):return
            protected=protected or n.tag in {'table','math','p'} or bool(classes(n)&{'options','source-panel'})
            if 'figure-group' in classes(n):
                (unsafe if protected else figures).append(n);return
            for child in n.children:inspect(child,protected)
        inspect(tree)
        if not figures or unsafe:continue
        try:sizes=[_image_sizes(f,asset_dir)[0] for f in figures]
        except (OSError,ValueError,IndexError,TypeError):continue
        def detach(n):
            children=[]
            for child in n.children:
                if child in figures:continue
                if isinstance(child,Node):
                    detach(child)
                    if classes(child)&{'print-layout-right','print-layout-side','print-layout-wrap','print-text','print-figures','print-figure-line'}:
                        children.extend(child.children);continue
                children.append(child)
            n.children=children
        detach(tree)
        panel_width=sum(w for w,_ in sizes)+FIGURE_GAP_MM*(len(sizes)-1)
        bottom=hints.get('layout') in {'bottom','text'} or hints.get('figure_flow')=='row'
        widths=natural_text_widths_mm(tree)
        prefix=f'{number}. '+(f'（{float(question["score"]):g}分）' if question.get('score') is not None else '')
        prefix_width=sum(_character_width(ch) for ch in prefix)
        available=175-panel_width-FIGURE_TEXT_GAP_MM
        safe_width=max([widths[0]+prefix_width,*widths[1:]]) if widths else None
        float_ok=(not bottom and available>=SOLUTION_TEXT_WIDTH_MM and
                  safe_width is not None and safe_width+2<=available)
        rows=[sizes] if float_ok else figure_rows_mm(sizes,175)
        lines=[];offset=0
        for row in rows:
            width=sum(w for w,_ in row)+FIGURE_GAP_MM*(len(row)-1)
            lines.append(Node('div',{'class':'print-figure-line','data-print-width-mm':str(width)},figures[offset:offset+len(row)]));offset+=len(row)
        panel=Node('div',{'class':'print-figures question-figure-panel'+(' side-figure-panel' if float_ok else ''),
                          'data-print-width-mm':str(panel_width if float_ok else 175)},lines)
        if float_ok:
            tree.children=[Node('div',{'class':'print-layout-right','data-print-side':'question'},[Node('div',{'class':'print-text'},tree.children),panel])]
        else:tree.children.append(panel)
        page['html']=serialize_print_node(tree)


def default_width(kind, role='diagram', complexity=None):
    """Reference length only; real images must use resolve_print_size."""
    level=complexity or ('complex' if role=='grid' else 'standard')
    return FIGURE_REFERENCE_MM['short' if kind in {'选择题','填空题'} else 'solution'][level]


def figure_caption(label, kind, number):
    """Keep source subfigure labels separate from generated question numbers."""
    label=re.sub(r'^第\s*\d+\s*题(?:\s*[·・]\s*)?', '', label.strip()).strip()
    if kind in {'选择题','填空题'}:
        return f'第{number}题'+(' · '+label if label else '')
    return label


def automatic_answer_lines(pages, asset_dir, target=3):
    """Credit only effective diagram height after text overlap and row sharing."""
    from .answer_space import answer_space_measurement
    return answer_space_measurement(pages, asset_dir, target)['lines']


def size_figures(pages, kind, number, asset_dir):
    def visit(node, width=None, role='diagram', option=False, complexity=None, panel_grid=None):
        if isinstance(node, str): return
        classes=set(node.attrs.get('class','').split())
        option=option or bool(classes & {'options','graphic-options','option-figure'})
        if 'source-panel' in classes: return
        if 'figure-group' in classes or node.tag == 'img':
            inherited=width is not None
            role='option' if option else (role if inherited else node.attrs.get('data-print-role',role))
            complexity=complexity if inherited else node.attrs.get('data-print-complexity',complexity)
            def first_image(n):
                if not isinstance(n,Node):return None
                if n.tag=='img':return n
                return next((found for c in n.children if (found:=first_image(c)) is not None),None)
            image=first_image(node)
            if not inherited and image is not None:
                role='option' if option else image.attrs.get('data-print-role',node.attrs.get('data-print-role',role))
                complexity=image.attrs.get('data-print-complexity',node.attrs.get('data-print-complexity',complexity))
                panel_grid=panel_grid_from_attrs(image.attrs) or panel_grid_from_attrs(node.attrs)
            requested=width if inherited else node.attrs.get('data-print-width-mm')
            if requested is None and image is not None:requested=image.attrs.get('data-print-width-mm')
            if image is not None:
                width,_=figure_size_from_source(image.attrs.get('src',''),asset_dir,kind,role,complexity,requested,panel_grid)
            else:width=float(requested) if requested is not None else default_width(kind,role,complexity)
            node.attrs['data-print-width-mm']=f'{width:g}'
            if complexity is not None:node.attrs['data-print-complexity']=complexity
            node.attrs['data-print-role']=role
            if panel_grid:
                node.attrs.update({'data-print-panel-rows':str(panel_grid['rows']),'data-print-panel-columns':str(panel_grid['columns'])})
            if 'figure-group' in classes and role!='option':
                caption=next((c for c in node.children if isinstance(c,Node) and 'figure-caption' in c.attrs.get('class','').split()),None)
                if caption is None:
                    caption=Node('div',{'class':'figure-caption'});node.children.append(caption)
                label=figure_caption(caption.text(),kind,number)
                if label:caption.children=[label]
                else:node.children.remove(caption)
        for child in node.children: visit(child,width,role,option,complexity,panel_grid)
        if 'graphic-options' in classes and 'shared-figure-row' not in classes:
            widths=[float(c.attrs['data-print-width-mm']) for c in node.children
                    if isinstance(c,Node) and 'data-print-width-mm' in c.attrs]
            node.attrs['data-print-columns']=str(graphic_option_columns(widths))
    for page in pages:
        tree=TreeParser(page['html']).root
        visit(tree)
        page['html']=serialize_print_node(tree)


def arrange_figure_rows(questions, teacher=False):
    """Move only independent diagrams; number all captions in export order."""
    if teacher: return questions
    questions=copy.deepcopy(questions)
    pending=[]
    def flush():
        # Choose rows over the whole short-question run. Greedy triples strand
        # a fourth diagram; greedy fours can steal from a later consecutive row.
        # Prefer fewer rows, shared rows over singletons, then nearby questions.
        best={len(pending):((0,0,0,()),())}
        for start in range(len(pending)-1,-1,-1):
            choices=[]
            for end in range(start+1,min(start+4,len(pending))+1):
                group=pending[start:end];count=len(group)
                span=group[-1][0]-group[0][0]+1
                if span>4 or sum(float(f.attrs.get('data-print-width-mm','32'))+4 for _,_,f in group)>175:break
                cost,tail=best[end]
                score=(cost[0]+1,cost[1]+(count==1),cost[2]+(span-count)*count,(-count,)+cost[3])
                choices.append((score,((start,end),)+tail))
            best[start]=min(choices,key=lambda choice:choice[0])
        groups=best[0][1]
        for start,end in groups:emit(pending[start:end])
        pending.clear()
    def emit(pending):
        if len(pending)>=2:
            figures=[]
            for index,tree,figure in pending:
                def remove(node):
                    children=[]
                    for child in node.children:
                        if child is figure: continue
                        if isinstance(child,Node):
                            remove(child)
                            if 'print-layout-right' in child.attrs.get('class','').split():
                                children.extend(child.children);continue
                        children.append(child)
                    node.children=children
                remove(tree)
                caption=next((n for n in figure.children if isinstance(n,Node) and 'figure-caption' in n.attrs.get('class','').split()),None)
                existing=caption.text() if caption else ''
                label=existing if existing.startswith(f'第{index+1}题') else f'第{index+1}题'+(' · '+existing if existing else '')
                if caption is None:
                    caption=Node('div',{'class':'figure-caption'});figure.children.append(caption)
                caption.children=[label]
                figures.append(figure)
                questions[index]['pages']=[{'id':'print','html':serialize_print_node(tree)}]
                questions[index]['stem_html']=questions[index]['pages'][0]['html']
                questions[index]['_figure_batch']=True
            first,last=pending[0][0],pending[-1][0]
            questions[first]['_figure_batch_start']=True
            questions[last]['_figure_batch_end']=True
            row=Node('div',{'class':'print-figures graphic-options shared-figure-row'},figures)
            questions[last]['pages'][0]['html']+=serialize_print_node(row)
            questions[last]['stem_html']=questions[last]['pages'][0]['html']
    candidates={}
    for index,q in enumerate(questions):
        kind=question_type(q)
        pages=q.get('pages',[])
        tree=TreeParser(''.join(p['html'] for p in pages)).root
        figures=[];images=[];unsafe=[]
        def inspect(n, protected=False):
            if isinstance(n,str): return
            cls=set(n.attrs.get('class','').split())
            protected=protected or n.tag in {'table','math'} or bool(cls & {'options','source-panel'})
            if n.tag=='p' and n.text().strip() and any(isinstance(c,Node) and c.tag=='img' for c in n.children): protected=True
            if 'figure-group' in cls:
                figures.append(n)
                if protected: unsafe.append(n)
            if n.tag=='img':
                images.append(n)
                if protected: unsafe.append(n)
            for c in n.children: inspect(c,protected)
        inspect(tree)
        if len(images)==1 and not figures and not unsafe:
            image=images[0]
            figure=Node('div',{'class':'figure-group','data-print-width-mm':image.attrs.get('data-print-width-mm','32')},[image])
            def wrap(n):
                for pos,child in enumerate(n.children):
                    if child is image: n.children[pos]=figure
                    elif isinstance(child,Node): wrap(child)
            wrap(tree)
            figures=[figure]
        eligible=kind in {'选择题','填空题'} and len(pages)==1 and len(figures)==1 and len(images)==1 and not unsafe and not q.get('answer_space')
        mode=(q.get('print_layout') or {}).get('figure_flow','auto')
        if eligible:
            width=float(figures[0].attrs.get('data-print-width-mm','99'))
            eligible=0<width<=165
        if eligible:candidates[index]=(tree,figures[0],width,mode)
        if mode in {'question-right','options-right'}:
            flush();continue
        if not eligible:
            # Text-only short questions and choice/fill boundaries do not stop
            # a row. Protected/option images and solutions remain boundaries.
            if images or kind not in {'选择题','填空题'}:flush()
            continue
        pending.append((index,tree,figures[0]))
    flush()
    for index,(tree,figure,width,mode) in candidates.items():
        q=questions[index]
        if q.get('_figure_batch') or mode=='row' or width>175-MIN_TEXT_WIDTH_MM-FIGURE_TEXT_GAP_MM:continue
        def remove(node):
            node.children=[c for c in node.children if c is not figure]
            for child in node.children:
                if isinstance(child,Node):remove(child)
        remove(tree)
        def flatten(node):
            children=[]
            for child in node.children:
                if isinstance(child,Node):
                    flatten(child)
                    if set(child.attrs.get('class','').split()) & {'print-figures','print-layout-right','print-text'}:
                        children.extend(child.children);continue
                children.append(child)
            node.children=children
        flatten(tree)
        options=next((n for n in tree.children if isinstance(n,Node) and 'options' in n.attrs.get('class','').split()),None)
        beside_options=options is not None and (mode=='options-right' or (mode=='auto' and (len(tree.text())>120 or width>48)))
        if beside_options:
            position=tree.children.index(options)
            side=Node('div',{'class':'print-layout-side','data-print-side':'options'},[Node('div',{'class':'print-text'},[options]),figure])
            tree.children[position]=side
        else:
            tree.children=[Node('div',{'class':'print-layout-side','data-print-side':'question'},[Node('div',{'class':'print-text'},tree.children),figure])]
        q['pages']=[{'id':'print','html':serialize_print_node(tree)}]
        q['stem_html']=q['pages'][0]['html']
    return questions
