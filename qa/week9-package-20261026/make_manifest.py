import json, re, html
from pathlib import Path

W = Path(__file__).parent
asset_records={x['id']:x for x in json.loads((W/'assets.json').read_text(encoding='utf-8'))}

# Small authoring helper: structured MathML, never rendered equation images.
def tex(s):
    pos = 0
    def group():
        nonlocal pos
        if pos < len(s) and s[pos] == '{':
            pos += 1
            result = seq('}')
            pos += 1
            return '<mrow>' + result + '</mrow>'
        return atom()
    def atom():
        nonlocal pos
        if pos >= len(s): return ''
        c = s[pos]; pos += 1
        if c == '\\':
            m = re.match(r'[A-Za-z]+', s[pos:])
            if m:
                name = m.group(); pos += len(name)
                if name == 'frac': return '<mfrac>'+group()+group()+'</mfrac>'
                if name == 'sqrt': return '<msqrt>'+group()+'</msqrt>'
                if name == 'overline': return '<mover accent="true">'+group()+'<mo>¯</mo></mover>'
                symbols={'angle':'∠','triangle':'△','cong':'≌','perp':'⊥','parallel':'∥','times':'×','cdot':'·','div':'÷','ne':'≠','le':'≤','ge':'≥','prime':'′','circ':'°'}
                return '<mo>'+symbols.get(name,name)+'</mo>'
        if c == '{':
            result = seq('}'); pos += 1
            return '<mrow>'+result+'</mrow>'
        if c in '([':
            end=')' if c=='(' else ']'
            result=seq(end); pos+=1
            return '<mrow><mo>'+c+'</mo>'+result+'<mo>'+end+'</mo></mrow>'
        if c.isdigit():
            while pos < len(s) and (s[pos].isdigit() or s[pos]=='.'): c+=s[pos]; pos+=1
            return '<mn>'+c+'</mn>'
        if c.isascii() and c.isalpha(): return '<mi>'+c+'</mi>'
        if c.isspace(): return '<mspace width="0.2em"/>'
        return '<mo>'+html.escape(c.replace('-', '−'))+'</mo>'
    def seq(end=None):
        nonlocal pos
        out=[]
        while pos < len(s) and s[pos]!=end:
            a=atom()
            while pos < len(s) and s[pos] in '^_':
                op=s[pos]; pos+=1
                a=('<msup>' if op=='^' else '<msub>')+a+group()+('</msup>' if op=='^' else '</msub>')
            out.append(a)
        return ''.join(out)
    body=seq()
    assert pos == len(s), (s,pos)
    return '<math xmlns="http://www.w3.org/1998/Math/MathML">'+body+'</math>'

def H(s):
    s=re.sub(r'\$(.+?)\$', lambda m:tex(m[1]),s,flags=re.S)
    return re.sub(r'_{3,}',lambda m:'<span class="blank" style="width:'+str(len(m[0])*.5)+'em"></span>',s).replace('。','.')
def p(s, cls=''): return '<p'+(' class="'+cls+'"' if cls else '')+'>'+H(s)+'</p>'
def options(*a):
    return '<div class="options">'+''.join('<div class="math-item"><span class="item-label">'+chr(65+i)+'.</span><span class="item-body">'+H(v)+'</span></div>' for i,v in enumerate(a))+'</div>'
def calc(*a):
    return '<div class="subitems calculation-items">'+''.join('<div class="math-item"><div class="calculation-prompt"><span class="item-label">('+str(i+1)+')</span><span class="item-body">'+H(v)+'</span></div></div>' for i,v in enumerate(a))+'</div>'

questions=[]
def add(n,body,figs=(),pages=None):
    specs={'q1-A':('option','standard'), 'q1-B':('option','standard'),'q1-C':('option','standard'),'q1-D':('option','standard'),'q6':('composite','standard',1,2),'q14':('composite','complex',1,2),'q21':('grid','complex'),'q24-12':('composite','standard',1,2),'q24-3':('diagram','standard')}
    pg=[]; hints=[]
    for index,(text,names) in enumerate(pages or [(body,figs)]):
        fs=[]
        for name in names:
            fid=f'week9-q{n}-p{index+1}-{name}'
            fs.append({'id':fid,'asset_id':'week9-'+name,'src':asset_records['week9-'+name].get('candidate',f'final/{name}.png'),'alt':('第1题选项'+name[-1] if name.startswith('q1-') else '第'+str(n)+'题'+({'q24-12':'图1、图2','q24-3':'图3'}.get(name,'题图'))),**({'label':name[-1]} if name.startswith('q1-') else {})})
            sp=specs.get(name,('diagram','simple' if name in ['q4','q5','q7','q9','q23'] else 'standard'))
            hint={'id':fid,'role':sp[0],'complexity':sp[1]}
            if len(sp)>2: hint['panel_grid']={'rows':sp[2],'columns':sp[3]}
            hints.append(hint)
        pg.append({'id':f'week9-q{n}-p{index+1}','html':text,'layout':'options' if n==1 else ('bottom' if fs else 'text'),'figures':fs})
    q={'id':f'week9-q{n}','number':str(n),'question_type':'选择题' if n<=10 else '填空题' if n<=16 else '解答题','sources':[{'file':r'C:\Users\MSI-NB\Downloads\初二数学第一学期第9周周末作业.pdf','page':1 if n<=8 else 2 if n<=18 else 3 if n<=23 else 4}],'pages':pg}
    if hints: q['print_layout']={'figures':hints}
    questions.append(q)

add(1,p('《国家宝藏》节目通过演绎文物背后的故事与历史，让更多的观众走进博物馆，让馆藏文物一个个鲜活起来.下面四幅图是我国一些博物馆的标志，其中不是轴对称图形的是（　　）.'),['q1-A','q1-B','q1-C','q1-D'])
add(2,p('下列等式中，从左到右的变形是因式分解的是（　　）.')+options(r'$x(x-3)=x^2-3x$',r'$x^2-5x+6=x(x-5)+6$',r'$x^2+3x+2=(x+1)(x+2)$',r'$x^2+x=x^2(1+\frac{1}{x})$'))
add(3,p('下列各式计算正确的是（　　）.')+options(r'$(a^3)^2=a^5$',r'$2a^2+4a^2=6a^4$',r'$(-2a^2)^3=-6a^6$',r'$a^3\cdot a^2=a^5$'))
add(4,p(r'如图，若$\triangle ABC\cong\triangle ADE$，则下列结论中不成立的是（　　）.')+options('$BC=DE$',r'$\angle BAD=\angle CAE$',r'$\angle CAE=\angle CDE$',r'$DA$平分$\angle BAC$'),['q4'])
add(5,p(r'如图，$\triangle ABC$和$\triangle DEF$中，$AB=DE$，$\angle B=\angle E$，下列哪一个条件无法证明$\triangle ABC\cong\triangle DEF$（　　）.')+options('$BF=CE$',r'$\angle A=\angle D$',r'$\angle ACB=\angle DFE$','$AC=DF$'),['q5'])
add(6,p(r'如图，已知$\angle AOB$与$\angle EO′F$，分别以$O$，$O′$为圆心，以同样长为半径画弧，分别交$OA$，$OB$于点$A′$，$B′$，交$O′E$，$O′F$于点$E′$，$F′$.以$B′$为圆心，以$E′F′$长为半径画弧，交弧$A′B′$于点$H$.下列结论不正确的是（　　）.')+options(r'$\angle AOB=2\angle EO′F$',r'$\angle AOB>\angle EO′F$',r'$\angle HOB=\angle EO′F$',r'$\angle AOH=\angle AOB-\angle EO′F$'),['q6'])
add(7,p('如图，直角三角形被挡住了一部分，小明根据所学知识很快就另外画出了一个与原来完全一样的三角形，这两个三角形全等的依据是（　　）.')+options('SAS','ASA','SSS','HL'),['q7'])
add(8,p(r'若关于$x$的多项式$(x^2+2x+4)(x+k)$展开后不含有一次项，则实数$k$的值为（　　）.')+options('$-1$','$2$','$3$','$-2$'))
add(9,p(r'如图，$O$是射线$CB$上一点，$\angle AOB=60^{\circ}$，$OC=6$ cm，动点$P$从点$C$出发沿射线$CB$以2 cm/s的速度运动，动点$Q$从点$O$出发沿射线$OA$以1 cm/s的速度运动，点$P$，$Q$同时出发，设运动时间为$t$ (s)，当$\triangle POQ$是等腰三角形时，$t$的值为（　　）.')+options('$2$','$2$ 或 $6$','$4$ 或 $6$','$2$ 或 $4$ 或 $6$'),['q9'])
add(10,p(r'如图，在$\triangle ABC$中，$\angle ABC=60^{\circ}$，$AD\perp BC$于$D$点，$AB=12$，$AD=6\sqrt{3}$.若点$E$、$F$分别是线段$AD$、线段$AB$上的动点，则$BE+EF$的最小值是（　　）.')+options('$6$','$12$',r'$6\sqrt{3}$',r'$12\sqrt{3}$'),['q10'])
add(11,p(r'计算：$(-2xy^2)^3=$______ .'))
add(12,p(r'若$(a-2)^0=1$有意义，则$a$的取值范围是____________ .'))
add(13,p(r'已知等腰三角形的一个内角为$80^{\circ}$，则这个等腰三角形的底角度数为____________ .'))
add(14,p(r'如图，“三等分角”大约是在公元前五世纪由古希腊人提出来的，借助如图所示的“三等分角仪”能三等分任一角.这个三等分角仪由两根有槽的棒$PB$，$PD$组成，两根棒在$P$点相连并可绕$P$转动，$C$点固定，$CP=OC=OA$，点$O$，$A$可在槽中滑动，若$\angle AOB=78^{\circ}$，则$\angle P$的度数是____________ .'),['q14'])
add(15,p(r'如图，在$\triangle ABC$中，$AB=8$，$BC=5$，以$B$为圆心，适当的长为半径画弧，交$AB$，$BC$于$D$，$E$两点，再分别以$D$，$E$为圆心，大于$\frac{1}{2}DE$的长为半径画弧，两弧交于点$F$，射线$BF$交$AC$于点$G$，则$\frac{S_{\triangle BCG}}{S_{\triangle ABG}}$的值为______ .'),['q15'])
add(16,p(r'如图，在四边形$ABCD$中，$BD$平分$\angle ABC$，$CD\perp BD$于点$D$，$AC=10$，$BC-AB=4$，延长$BA$、$CD$交于点$E$，则$AE$的值为____________ ，$\triangle ADC$面积的最大值为____________ .'),['q16'])
add(17,p('计算：')+calc(r'$m\cdot(-m)^5+(-m^2)^3$',r'$(-4ab^3+8a^2b^2)\div(4ab)-(2a+b)(a-b)$'))
add(18,p('分解因式：')+calc(r'$16a^2-4$；',r'$-2a^3+12a^2-18a$；',r'$2(a+3)^2+a+3$；',r'$(p-4)(p+1)+3p$.'))
add(19,p(r'先化简，再求值：$(2x+3y)^2-(2x+y)(2x-y)$，其中$x=1$，$y=-1$.'))
add(20,p(r'如图，已知点$B$、$E$、$F$、$C$在同一条直线上，$\angle A=\angle D$，$BF=CE$，且$AB\parallel CD$，求证：$AE=DF$.'),['q20'])
ctx21=p(r'如图所示，在平面直角坐标系中，$\triangle ABC$的三个顶点坐标分别为$A(1,1)$，$B(4,2)$，$C(2,3)$.','continuation-context')
add(21,'',pages=[(ctx21+p(r'(1) 在图中画出$\triangle ABC$关于$y$轴对称的图形$\triangle A_1B_1C_1$；并写出点$B_1$的坐标____________ .'),['q21']),(ctx21+p(r'(2) 在$x$轴上找一点$P$，使$PA+PB$最小，请标出$P$点，并写出点$P$的坐标____________ .')+p(r'(3) 若存在点$D$使得$\triangle ABC$与$\triangle ACD$全等（点$B$不与点$D$重合），直接写出点$D$的坐标____________ .'),['q21'])])
ctx22=p('探究活动：','continuation-context')
add(22,'',pages=[(ctx22+p('(1) <strong>探究规律：</strong>')+''.join(p(v) for v in [r'$15^2=15\times15=225=(1\times2)\times100+25$；',r'$25^2=25\times25=625=(2\times3)\times100+25$；',r'$35^2=35\times35=1225=(3\times4)\times100+25$；',r'$45^2=$______；','……']),[]),(ctx22+p(r'(2) <strong>猜想规律：</strong> $\overline{a5}^{2}=$______（填序号）；')+p(r'（注：$\overline{a5}$表示十位上数字是$a$，个位上数字是5的两位数，$\overline{a5}^{2}$表示此两位数的平方.）')+p(r'①$100a^2+a+25$；②$100a(a+1)+25$；③$100a(a-1)+25$.')+p(r'(3) <strong>推理说明：</strong> $\overline{a5}^{2}$是25的倍数.'),[])])
ctx23=p(r'如图，在$\triangle ABC$中，','continuation-context')
add(23,ctx23+p(r'(1) 尺规作图，过点$B$作$BD\perp AC$，垂足为$D$，在$BC$的延长线上截取$CE=CD$，连接$DE$.（不写作法，保留作图痕迹）')+p(r'(2) 在(1)的条件之下，若$CE=CD=AD$，且$BD=ED$，试判断$\triangle ABC$的形状，并证明你的结论.'),['q23'])
ctx24=p('【探索发现】数学活动课上，老师准备了如图1的一个长为$4b$，宽为$a$（$a>b$）的长方形，沿图中虚线用剪刀平均分成四块小长方形，然后按如图2所示的形状拼成一个大正方形.')
add(24,'',pages=[(ctx24+p(r'(1) 观察图1，图2，请写出$(a+b)^2$，$(a-b)^2$，$ab$之间的等量关系是：____________；')+p(r'(2) 【解决问题】若$(x+y)^2=28$，$xy=3$，且$x<y$，则$x-y=$____________；'),['q24-12']),(p('(3) 【实际应用】')+p(r'学校计划用一块梯形区域开展科技节活动，如图3所示.已知$AC\perp BD$于点$O$，$AO=OB$，$DO=OC$.计划在$\triangle AOD$和$\triangle BOC$区域内展示无人机和机器人表演，在$\triangle AOB$和$\triangle DOC$区域内分别是主舞台和观众区，经测无人机和机器人表演区域的面积和为84平方米，$AC=20$米，求主舞台和观众区的面积和.'),['q24-3']),(p('(4) 【拓展提升】')+p(r'已知$a^2-b^2=5$，$ab=6$，求$2a+3b$的值.'),[])])
definition=p(r'在平面直角坐标系$xOy$中，已知点$P(a,b)$，对于点$P$、实数$t$和非零实数$m$，给出如下定义：过点$T(t,0)$作$x$轴的垂线$l$，过点$P$作直线$l$的对称点$Q$；若$m>0$，将点$Q$向上平移$|m|$个单位得到点$R$，若$m<0$，将点$Q$向下平移$|m|$个单位得到点$R$；我们称点$R$为点$P$的“$t$～$m$滑移反射点”.','continuation-context')
add(25,'',pages=[(definition+p(r'例如，已知，当$t=0$，$m=-1$时，点$P(1,3)$，点$P$的$0$～$-1$滑移反射点$R$的坐标为$(-1,2)$.')+p(r'(1) 已知点$M(-2,3)$.','continuation-context')+p(r'①当$t=0$，$m=1$时，则点$M$的“$0$～$1$滑移反射点”坐标为____________ .')+p(r'②已知点$N(3,4)$是点$M$的“$t$～$m$滑移反射点”，则$t=$____________ .'),[]),(definition+p(r'(1) 已知点$M(-2,3)$.','continuation-context')+p(r'③如果点$R$是点$M$的“$t$～$m$滑移反射点”，且点$R$在第一象限，$\triangle OMR$是等腰直角三角形，请求出所有符合条件的$t$值.'),[]),(definition+p(r'(2) 已知$A(-3,3)$，$B(-3,1)$，$C(-1,3)$，$\triangle ABC$上任意一点的“$t$～$m$滑移反射点”组成的图形记为图形$G$；如果存在$t$，$m$，使图形$G$与$\triangle ABC$有且只有一个公共点，直接写出符合条件的$t$的取值范围：____________ .'),[])])

sections=[{'id':'week9-choice','title':'一、选择题','questions':questions[:10]},{'id':'week9-fill','title':'二、填空题','questions':questions[10:16]},{'id':'week9-solution','title':'三、解答题','questions':questions[16:]}]
base=json.loads((W/'existing-catalog.json').read_text(encoding='utf-8'))[0][:2]
paths={sec['id']:base+[{'id':'week9-work','title':'第9周周末作业','kind':'lesson'},{'id':sec['id'],'title':sec['title'],'kind':'section'}] for sec in sections}
manifest={'id':'g8-semester1-week9-20261026','title':'初二数学第一学期第9周周末作业','source_files':[r'C:\Users\MSI-NB\Downloads\初二数学第一学期第9周周末作业.pdf'],'chapters':[{'id':'week9-original-chapter','title':'周末作业','lessons':[{'id':'week9-work','title':'第9周周末作业','sections':sections}]}],'catalog':{'source':{'id':'week9-original','title':'第9周周末作业原卷'},'paths':paths},'classroom':{'figure_height':360,'figure_center_x':1040,'figure_top':350,'figure_right':1514,'figure_max_width':1200,'figure_text_gap':18},'originals':[{'id':'week9-original-pdf','title':'初二数学第一学期第9周周末作业原稿','src':r'C:\Users\MSI-NB\Downloads\初二数学第一学期第9周周末作业.pdf','lesson_ids':['week9-work']}]}
(W/'manifest.json').write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding='utf-8')
inventory={'source_pages':4,'questions':25,'section_counts':[10,6,9],'classroom_pages':sum(len(q['pages']) for q in questions),'assets':18,'question_pages':{q['number']:[s['page'] for s in q['sources']] for q in questions},'grouping_notes':{'q6':'两角作图对照共同使用，保留1×2组合','q14':'实体三等分仪与抽象示意同时使用，保留1×2组合','q24':'图1、图2是同一剪拼过程，保留1×2；图3单独服务第(3)问，独立课堂页'},'answers':'未添加答案，原卷例算全部属于正文','approval':'等待用户批准当前候选，禁止构建发布包'}
(W/'inventory.json').write_text(json.dumps(inventory,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps(inventory,ensure_ascii=False))
