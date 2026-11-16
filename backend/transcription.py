"""Conservative geometry based transcription of static source-panel SVGs.
Never executes courseware. Candidates require visual review; originals retained.
"""
import collections,hashlib,html,json,re,unicodedata,xml.etree.ElementTree as ET
from pathlib import Path
TRANSCRIPTION_VERSION='svg-data-text-coordinate-v8'
NS='{http://www.w3.org/2000/svg}'
NUM=r'[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?'

def strip_question_label(markup, number):
    """Remove a separate recovered source label using explicit number metadata.

    Formulas such as 3x and quantities such as 3个三角形 remain content.
    Some source PDFs use a bare bold number without a following dot.
    """
    from .content_tree import Node, TreeParser
    from .content_tree import serialize_print_node
    if not str(number).isdigit():return markup
    root=TreeParser(markup).root
    paragraph=next((n for n in root.children if isinstance(n,Node) and n.tag=='p'),None)
    if paragraph is None:return markup
    children=paragraph.children
    while children and isinstance(children[0],str) and not children[0].strip():children.pop(0)
    if len(children)<2:return markup
    first,following=children[:2]
    if not isinstance(first,Node) or first.tag!='math' or first.text().strip()!=str(number) or not isinstance(following,str):return markup
    dotted=re.match(r'^\s*[.．、]\s*',following)
    introduction=re.match(r'^\s*(?:\[|【|下列|若|求|已知|如图|把|计算|先|用|阅读|新情境|某|欢欢|分解|对于|世界|设|解方程|通过|将|一个|观察|我们|多项式|在|整式|分式|通分|当|教材|定义|如果|不改变)',following)
    if not dotted and not introduction:return markup
    children.pop(0)
    if dotted:children[0]=following[dotted.end():]
    return serialize_print_node(root)
def matrix(element):
    m=re.fullmatch(r'matrix\((.*?)\)',element.get('transform',''))
    return list(map(float,re.findall(NUM,m.group(1)))) if m else [1,0,0,1,0,0]
def token(c):
    c=html.escape(c)
    if c.isdigit():return '<mn>'+c+'</mn>'
    if re.fullmatch('[A-Za-zα-ωΑ-Ωπ]',html.unescape(c)):return '<mi>'+c+'</mi>'
    if re.fullmatch(r'[+−=×÷()（）/<>≤≥∠°·－-]',html.unescape(c)):return '<mo>'+c+'</mo>'
    return '<mtext>'+c+'</mtext>'
def mathwrap(body):return '<math xmlns="http://www.w3.org/1998/Math/MathML">'+body+'</math>'
def render_row(items,base=None):
    if not items:return ''
    items=sorted(items,key=lambda c:c['x']);base=base or max(c['size'] for c in items)
    normal=[c for c in items if c['size']>=base*.82]
    baseline=sorted(c['y'] for c in normal)[len(normal)//2] if normal else max(c['y'] for c in items)
    out=[];last_script=None
    for index,c in enumerate(items):
        if index and items[index-1]['text'] in ('(','（') and c['text'] in (')','）') and c['x']-items[index-1]['x']>base:
            out.append('<mtext>'+('　'*max(1,round((c['x']-items[index-1]['x'])/base)))+'</mtext>')
        body=c.get('math') or token(c['text'])
        role='sup' if c['size']<base*.82 and c['y']<baseline-base*.13 else ('sub' if c['size']<base*.82 and c['y']>baseline+base*.12 else None)
        if role and out:
            if last_script and last_script[0]==role and abs(last_script[1]-c['y'])<base*.25:
                previous=out.pop();tag='msup' if role=='sup' else 'msub'
                node=ET.fromstring(previous);base_xml=ET.tostring(node[0],encoding='unicode');script_xml=ET.tostring(node[1],encoding='unicode')
                out.append('<'+tag+'>'+base_xml+'<mrow>'+script_xml+body+'</mrow></'+tag+'>')
            else:
                operand=out.pop()
                if operand in ('<mo>)</mo>','<mo>）</mo>'):
                    grouped=[operand];depth=1
                    while out and depth:
                        prior=out.pop();grouped.insert(0,prior)
                        if prior in ('<mo>)</mo>','<mo>）</mo>'):depth+=1
                        elif prior in ('<mo>(</mo>','<mo>（</mo>'):depth-=1
                    operand='<mrow>'+''.join(grouped)+'</mrow>'
                tag='msup' if role=='sup' else 'msub';out.append('<'+tag+'>'+operand+body+'</'+tag+'>')
            last_script=(role,c['y'])
        else:out.append(body);last_script=None
    return '<mrow>'+''.join(out)+'</mrow>'
def render_mixed(row):
    nodes=list(ET.fromstring(row));out=[];math_parts=[];i=0
    def flush():
        if math_parts:out.append(mathwrap('<mrow>'+''.join(math_parts)+'</mrow>'));math_parts.clear()
    while i<len(nodes):
        n=nodes[i];value=''.join(n.itertext())
        if i==0 and n.tag=='mi' and value in 'ABCD' and i+1<len(nodes) and ''.join(nodes[i+1].itertext())=='.':
            flush();out.append('<span class="option-label">'+value+'.</span>');i+=2;continue
        if n.tag=='mtext':
            flush()
            if value and set(value)=={'_'}:
                blank=value
                while i+1<len(nodes) and nodes[i+1].tag=='mtext' and ''.join(nodes[i+1].itertext())=='_':blank+='_';i+=1
                out.append('<span class="blank">'+blank+'</span>')
            else:out.append(html.escape(value))
        else:math_parts.append(ET.tostring(n,encoding='unicode'))
        i+=1
    flush();return ''.join(out)
def transcribe_svg(path,gid_map):
    root=ET.fromstring(Path(path).read_text(encoding='utf8'));glyphs=[];warnings=[];recovered=0;bars=[];other=[]
    seen_glyphs=set();overprints=0
    from .transcription_fonts import GLYPH_SIGNATURES
    signatures=GLYPH_SIGNATURES
    definitions={e.get('id'):e for e in root.findall('.//{*}path') if e.get('id')}
    for e in root:
        tag=e.tag.split('}')[-1]
        if tag=='use':
            if 'data-text' not in e.attrib:warnings.append('glyph_missing_data_text');continue
            c=e.get('data-text');gid=e.get('{http://www.w3.org/1999/xlink}href','').split('_')[-1]
            # PDF simulated bold draws the SAME positioned glyph twice (fill,
            # then stroke). It is one character, not "教教材材" or doubled math.
            key=(c,e.get('{http://www.w3.org/1999/xlink}href',''),e.get('transform',''))
            if key in seen_glyphs:
                overprints+=1;continue
            seen_glyphs.add(key)
            if '\ufffd' in c or any(0xd800<=ord(x)<=0xdfff for x in c):
                definition=definitions.get(e.get('{http://www.w3.org/1999/xlink}href','').lstrip('#'))
                recovered_char=signatures.get(hashlib.sha256(definition.get('d','').encode()).hexdigest()) if definition is not None else None
                if recovered_char:c=recovered_char;recovered+=1
                else:warnings.append('unresolved_glyph_'+gid)
            is_superscript=bool(c) and all(ch in '⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁽⁾ⁿ' for ch in c)
            c=c if all(0x2460<=ord(x)<=0x2473 for x in c) else unicodedata.normalize('NFKC',c);m=matrix(e)
            glyphs.append({'x':m[4],'y':m[5]-abs(m[0])*.33 if is_superscript else m[5],'size':abs(m[0])*.67 if is_superscript else abs(m[0]),'text':c,'gid':gid})
        elif tag not in ('defs','title','desc'):
            # MuPDF fraction rules are stroked horizontal paths, never glyph outlines.
            d=e.get('d','');v=re.fullmatch(r'M('+NUM+r')\s+('+NUM+r')H('+NUM+r')',d)
            if v:
                x,y,x2=map(float,v.groups());m=matrix(e);bars.append((x*m[0]+m[4],x2*m[0]+m[4],y*m[3]+m[5],e))
            else:other.append(e)
    original_glyphs=[dict(c) for c in glyphs]
    decimal_dots=set()
    for dot in glyphs:
        if dot['text']!='.':continue
        digits=[g for g in glyphs if g['text'].isdigit() and abs(g['y']-dot['y'])<dot['size']*.15]
        left=any(0<dot['x']-g['x']<=dot['size']*.7 for g in digits)
        right=any(0<g['x']-dot['x']<=dot['size']*.6 for g in digits)
        if left and right:decimal_dots.add((dot['x'],dot['y']))
    base=max((c['size'] for c in glyphs),default=35);fractions=0
    from .transcription_graphics import classify_graphics
    classified=classify_graphics(path)
    fraction_rule_indices={i for i,e in enumerate(root) if any(e is bar[3] for bar in bars)}
    primitive_evidence=classified['primitives'];deferred=[];other=[]
    # Add scalable brackets BEFORE fractions: an empty bracket is still a
    # numerator/denominator, and its font size follows its actual height.
    for primitive in primitive_evidence:
        box=primitive['bbox'];kind=primitive['kind']
        if kind=='delimiter' and primitive['value']!='{':
            size=min(base,(box[3]-box[1])*1.07)
            baseline=(box[1]+box[3])/2+size*.28 if box[3]-box[1]>base else box[3]-size*.1
            glyphs.append({'x':box[0],'y':baseline,'size':size,'text':primitive['value']})
        elif kind in ('blank','minus'):
            bars.append((box[0],box[2],(box[1]+box[3])/2,None))
        elif kind!='graphic':deferred.append(primitive)
        else:other.append(primitive)
    # Classification also sees the simple rules already found by the parser.
    unique={tuple(round(v,4) for v in bar[:3]):bar for bar in bars}
    for x1,x2,y,e in sorted(unique.values(),key=lambda b:abs(b[1]-b[0])):
        lo,hi=sorted((x1,x2))
        overlined=[c for c in glyphs if lo-base*.05<=c['x']<hi-base*.03 and re.fullmatch('[A-Za-z0-9α-ωΑ-Ω]+',c['text']) and c['size']>=base*.82 and c['size']*.65< c['y']-y <c['size']*1.1]
        small_numerator=any(lo-base*.05<=c['x']<hi-base*.03 and y-base*1.1<c['y']<y-base*.03 and (c['size']<base*.82 or (re.fullmatch('[A-Za-z0-9α-ωΑ-Ω]+',c['text']) and y-c['y']<c['size']*.7)) for c in glyphs)
        if overlined and not small_numerator:
            # An overbar sits above full-size digits/letters. Text from the
            # preceding prose line is not a fraction numerator.
            glyphs=[c for c in glyphs if c not in overlined]
            glyphs.append({'x':lo,'y':max(c['y'] for c in overlined),'size':base,'text':'','math':'<mover accent="true">'+render_row(overlined)+'<mo>¯</mo></mover>'})
            continue
        lo,hi=sorted((x1,x2));near=[c for c in glyphs if lo-base*.05<=c['x']<hi-base*.03 and abs(c['y']-y)<base*1.1 and (c['text'] not in (';',',','.','。','；','，') or (c['text']=='.' and (c['x'],c['y']) in decimal_dots))]
        above=[c for c in near if c['y']<y-base*.03];below=[c for c in near if c['y']>y+base*.08]
        if above and below:
            glyphs=[c for c in glyphs if c not in near];fractions+=1
            glyphs.append({'x':lo,'y':y+base*.24,'size':base,'text':'','math':'<mfrac>'+render_row(above)+render_row(below)+'</mfrac>'})
        else:
            neighbor=min(glyphs,key=lambda g:abs(g['x']-(lo+hi)/2)+abs(g['y']-base*.33-y)*2) if glyphs else None
            baseline=neighbor['y'] if neighbor and abs(neighbor['y']-base*.33-y)<base*.5 else y+base*.33
            glyphs.append({'x':lo,'y':baseline,'size':base,'text':'_'*max(2,round((hi-lo)/(base*.5))) if hi-lo>base*1.6 else '−'})
    for primitive in deferred:
        box=primitive['bbox']
        if primitive['kind']=='root':
            b=primitive['radicand_bbox']
            inside=[g for g in glyphs if b[0]-base*.1<=g['x'] and g['x']+g['size']*.2<b[2] and b[1]-base*.2<=g['y']<=b[3]+base*.3]
            if inside:
                glyphs=[g for g in glyphs if g not in inside]
                glyphs.append({'x':box[0],'y':max(g['y'] for g in inside),'size':base,'text':'','math':'<msqrt>'+render_row(inside)+'</msqrt>'})
            else:other.append(primitive);warnings.append('radical_radicand_unresolved')
        elif primitive.get('value')=='{':
            # A brace spans multiple equation baselines; its contents form an
            # mtable so surrounding prose keeps its own reading order.
            inside=sorted([g for g in glyphs if g['x']>=box[2] and box[1]<=g['y']<=box[3]+base*.15],key=lambda g:g['x'])
            end=box[2]
            for g in inside:
                if re.search('[\u4e00-\u9fff]',g['text']) or g['x']-end>base*1.3:break
                end=max(end,g['x']+g['size']*.65)
            inside=[g for g in inside if g['x']<end and not re.search('[\u4e00-\u9fff]',g['text'])]
            rows=[]
            for g in sorted(inside,key=lambda g:g['y']):
                if not rows or abs(g['y']-rows[-1][0]['y'])>base*.32:rows.append([])
                rows[-1].append(g)
            if len(rows)>=2:
                glyphs=[g for g in glyphs if g not in inside]
                body='<mrow><mo stretchy="true">{</mo><mtable>'+''.join('<mtr><mtd>'+render_row(row,base)+'</mtd></mtr>' for row in rows)+'</mtable></mrow>'
                glyphs.append({'x':box[0],'y':(box[1]+box[3])/2+base*.3,'size':base,'text':'','math':body})
            else:other.append(primitive);warnings.append('equation_system_unresolved')
    # Group by full-size baselines, attaching smaller scripts to the closest line.
    baselines=[]
    for c in sorted((c for c in glyphs if c['size']>=base*.82),key=lambda c:c['y']):
        if not baselines or min(abs(c['y']-b) for b in baselines)>base*.32:baselines.append(c['y'])
    if not baselines:baselines=[min((c['y'] for c in glyphs),default=0)]
    lines=collections.defaultdict(list)
    for c in glyphs:
        def line_score(b):
            delta=b-c['y']
            return abs(delta)*(0.75 if c['size']<base*.82 and delta>=0 else 1.5 if c['size']<base*.82 else 1)
        lines[min(baselines,key=line_score)].append(c)
    paragraphs=[]
    for _,v in sorted(lines.items()):
        v=sorted(v,key=lambda c:c['x']);cuts=[]
        for j,c in enumerate(v[:-1]):
            # A source option begins a visual line or follows a column-sized gap.
            # The last letter of AB. / ∠B. remains mathematical prose.
            boundary=j==0 or c['x']-v[j-1]['x']>base*1.6
            if boundary and c['text'] in ('A','B','C','D') and v[j+1]['text']=='.' and abs(c['y']-v[j+1]['y'])<base*.2:cuts.append(j)
        if cuts:
            if cuts[0]:paragraphs.append('<p class="transcribed-line">'+render_mixed(render_row(v[:cuts[0]],base))+'</p>')
            for pos,start in enumerate(cuts):
                end=cuts[pos+1] if pos+1<len(cuts) else len(v)
                paragraphs.append('<p class="option">'+render_mixed(render_row(v[start:end],base))+'</p>')
        else:paragraphs.append('<p class="transcribed-line">'+render_mixed(render_row(v,base))+'</p>')
    result=''.join(paragraphs)
    # Strip only a leading decimal question label, never parenthesized subquestions.
    result=re.sub(r'^(<p class="transcribed-line">)(?:<math[^>]*>(?:<mn>\d+</mn>)+</math>|<math[^>]*><mrow>(?:<mn>\d+</mn>)+</mrow></math>)[.．、]',r'\1',result)
    from .content_tree import TreeParser
    from .content_tree import serialize_print_node
    from .calculation_semantics import normalize_numbered_exercises
    tree=TreeParser(result).root
    from .page_references import normalize_page_references
    normalize_page_references(tree)
    normalize_numbered_exercises(tree)
    result=serialize_print_node(tree)
    if re.search(r'<ms(?:up|ub)><mtext>[:;,.]',result):warnings.append('script_without_mathematical_base')
    if re.search(r'<mtext>[.,;:]</mtext></ms(?:up|ub)>',result):warnings.append('punctuation_misread_as_script_requires_review')
    if other:warnings.append('non_fraction_vector_graphics_require_region_review')
    if not glyphs:warnings.append('no_editable_glyphs')
    # Geometry evidence makes all automatic decisions auditable.
    return result,{'glyph_count':len(original_glyphs),'glyph_recovered':recovered,'overprint_glyphs_removed':overprints,'fraction_count':fractions,'nonfraction_paths':len(other),'warnings':sorted(set(warnings)),'glyphs':original_glyphs,'primitives':primitive_evidence,'review_notes':['vector_math_geometry_automatically_reconstructed'] if primitive_evidence else []}

def transcribe_question(question,assets):
    """Return a reviewable override for current source panels, never human approval."""
    pages=[];details=[];warnings=[]
    for page in question['pages']:
        def replace(match):
            name=match.group(1)
            if not name.endswith('.svg'):warnings.append('raster_source_panel');return match.group(0)
            body,evidence=transcribe_svg(Path(assets)/name,{})
            from .content_tree import catalog
            checked=catalog().get(Path(name).stem)
            if checked:
                if hashlib.sha256((Path(assets)/name).read_bytes()).hexdigest()!=Path(name).stem:
                    raise ValueError('已核验正文素材hash不匹配：'+name)
                body=checked['html'];evidence['method']='checked_catalog';evidence['warnings']=[]
                evidence['review_notes']=['panel_body_from_checked_catalog_question_not_human_verified']
            details.append(dict(asset=name,**evidence));warnings.extend(evidence['warnings'])
            return '<div class="editable-transcription">'+body+'</div>'+('<div class="unresolved-source-graphic">'+match.group(0)+'</div>' if evidence['warnings'] else '')
        stem=re.sub(r'<img[^>]*class="source-panel"[^>]*src="/assets/([^"]+)"[^>]*>',replace,page['html'])
        pages.append(dict(id=page['id'],html=stem))
    if not details:return None
    status='pending' if warnings else 'structured_candidate'
    return {'stem_html':''.join('<div class="source-page">'+p['html']+'</div>' for p in pages),'pages':pages,'transcription':{'status':status,'reason':'; '.join(sorted(set(warnings))),'method':TRANSCRIPTION_VERSION,'verified':False,'review_notes':sorted(set(note for e in details for note in e.get('review_notes',[]))),'evidence':[{'asset':e['asset'],'method':e.get('method',TRANSCRIPTION_VERSION),'glyph_count':e['glyph_count'],'glyph_recovered':e['glyph_recovered'],'fraction_count':e['fraction_count'],'nonfraction_paths':e['nonfraction_paths'],'warnings':e['warnings'],'primitive_counts':dict(collections.Counter(p['kind'] for p in e['primitives'])),'review_notes':e.get('review_notes',[])} for e in details]},'_evidence':details}
