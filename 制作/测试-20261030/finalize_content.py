exec((__import__('pathlib').Path(__file__).parent/'correct_content.py').read_text(encoding='utf-8').split("for line in texts.strip().splitlines():")[0])
for line in (texts.strip()+'\n'+(W/'extra-corrections.txt').read_text(encoding='utf-8').strip()).splitlines():
 key,t=line.split(' ',1);setq(key,t)
more=r'''
test3-q25 （本小题14分）如图1，已知点A(1，a)，AH⊥x轴，垂足为H，将线段AO平移至线段BC，点B(b，0)，其中点A与点B对应，点O与点C对应，a、b满足$\sqrt{4-a}+(b-3)^2=0$. // (1)填空：①直接写出A、B、C三点的坐标：A______，B______，C______；②三角形AOH的面积=______. // (2)如图1，若点D(m，n)在线段OA上，证明：4m=n. // (3)如图2，连接OC，动点P从点B开始在x轴上以每秒3个单位的速度向左运动，同时点Q从点O开始在y轴上以每秒1个单位的速度向下运动.若经过t秒，三角形AOP与三角形COQ的面积相等，试求t的值及点P的坐标.
test5-q25 （本小题14分）如图1，在平面直角坐标系中，已知A(a，0)、B(b，0)，其中a、b满足$\sqrt{a+3}+|b-2|=0$. // (1)填空：a=______，b=______； // (2)若在第四象限内有一点P(2，m)，请用含m的式子表示△ABP的面积； // (3)在(2)条件下，线段AP与y轴相交于C，当m=−2时，点D是y轴上的一动点，当满足△APD的面积是△ABP的面积的2倍时，求点D的坐标.
test7-q23 （本小题12分）在平面直角坐标系中，点A(x，3)、B(2，y)，x、y满足关系式$\sqrt{2x+y+3}+|y-1|=0$. // (1)x=______，y=______； // (2)平面直角坐标系中有一点C(2，m).①若直线AC与x轴平行，求此时三角形ABC的面积；②记三角形ABC的面积为S₁，三角形AOB的面积为S₂，当S₁=2S₂时，求m的值.
test7-q24 （本小题11分）定义：使方程（组）与不等式（组）同时成立的未知数的值称为此方程（组）和不等式（组）的“梦想解”.例：已知方程2x+1=3与不等式x+2>0，方程的解为x=1，使得不等式也成立，则称“x=1”为方程2x+1=3和不等式x+2>0的“梦想解”. // (1)已知①x−1<2；②2(x+3)>8；③$\frac{x-1}{2}<3$，则方程2x−1=5的解是该方程与①、②、③中的不等式______的“梦想解”； // (2)若关于x、y的二元一次方程组$\begin{cases}2x+y=5k+2\\x-y=k-5\end{cases}$的解是该方程组与不等式组$\begin{cases}x+y\ge3\\x-y<-2\end{cases}$的“梦想解”，求k的整数解.
test7-q25 （本小题14分）【材料阅读】亲爱的同学，请耐心阅读、仔细体会，你将豁然开朗！ // 二元一次方程x−y=1有无数个解，如$\begin{cases}x=-1\\y=-2\end{cases}$，$\begin{cases}x=0\\y=-1\end{cases}$，$\begin{cases}x=1\\y=0\end{cases}$，$\begin{cases}x=2\\y=1\end{cases}$，…，在平面直角坐标系中，将这些解分别看成点(−1，−2)、(0，−1)、(1，0)、(2，1)…，可以发现这些点在同一条直线l上（如图1所示），且该直线l上任意点的坐标都是方程x−y=1的解.事实上，以任意二元一次方程的解为坐标的点都在同一条直线上，我们把这条直线叫做该方程的图象. // (1)【理解运用】下列各点中，在方程2x+y=4的图象上的有______（填序号）①(0，4)，②(2，0)，③(3，2)，④$(\frac52,-1)$. // (2)在图2所示的平面直角坐标系中，分别画出方程2x+y=4的图象直线l₁和方程x−y=−1的图象直线l₂，直线l₁与l₂相交于点M，求点M的坐标. // (3)【问题延伸】若点P(m，a)和点Q(m，b)分别在(2)中直线l₁和直线l₂上，且线段PQ≤6，求m的取值范围.
'''
for line in more.strip().splitlines():
 key,t=line.split(' ',1);setq(key,t)
def table(headers,rows):
 return '<table><thead><tr>'+''.join('<th>'+H(v)+'</th>' for v in headers)+'</tr></thead><tbody>'+''.join('<tr>'+''.join('<td>'+H(v)+'</td>' for v in row)+'</tr>' for row in rows)+'</tbody></table>'
setq('test1-q21','（本小题12分）羊城书香浓郁，某校为进一步提升学生阅读水平，组织学生参加阅读大赛.从中抽取部分学生阅读大赛的成绩（得分取正整数，满分为100分）进行统计分析，请根据下列尚未完成的统计图表，解答问题. // (1)本次抽样调查的样本容量为______，表中a=______，并补全频数分布直方图； // (2)若把各组的分数段所占的百分比绘制成扇形统计图，则第三组对应的扇形圆心角的度数是______； // (3)该校一共组织2000名学生参加阅读大赛，若抽取的样本具有较好的代表性，且成绩超过80分为优秀，请估计该校学生中阅读能力优秀的约有多少人？')
tab=table(['组别','分数段','频数','百分比'],[['一','50.5～60.5','16','8%'],['二','60.5～70.5','30','15%'],['三','70.5～80.5','50','25%'],['四','80.5～90.5','a','40%'],['五','90.5～100.5','24','12%']])
Q['test1-q21']['pages'][0]['html']=Q['test1-q21']['pages'][0]['html'].replace('</p>','</p>'+tab,1)
Q['test4-q4']['pages'][0]['html']=Q['test4-q4']['pages'][0]['html'].replace('</p>','</p>'+table(['x','1.61','1.62','1.63','1.64','1.65'],[['$x^2$','2.5921','2.6244','2.6569','2.6896','2.7225']]),1)
setq('test4-q10',r'已知关于x、y的二元一次方程ax+by=c的解如右表，关于x、y的二元一次方程mx−ny=k的解如下表.则关于x、y的二元一次方程组$\begin{cases}ax-by=2c\\mx+ny=2k\end{cases}$的解是（　　）. // A. $\begin{cases}x=-6\\y=-8\end{cases}$；B. $\begin{cases}x=-6\\y=8\end{cases}$；C. $\begin{cases}x=-\frac32\\y=-2\end{cases}$；D. $\begin{cases}x=-\frac32\\y=2\end{cases}$')
Q['test4-q10']['pages'][0]['html']=Q['test4-q10']['pages'][0]['html'].replace('</p>','</p>'+table(['x','…','−4','−3','−2','−1','0','1','…'],[['y','…',r'$\frac{14}3$','4',r'$\frac{10}3$',r'$\frac83$','2',r'$\frac43$','…']])+table(['x','…','−4','−3','−2','−1','0','1','…'],[['y','…',r'$\frac{11}2$','4',r'$\frac52$','1',r'$-\frac12$','−2','…']]),1)
setq('test6-q23','某公园的门票价格如下表所示. // 某校七年级(1)、(2)两个班去游览公园，其中七年级(1)班人数较少，不足50人，七年级(2)班人数较多，超过50人，但是不超过100人.如果两个班都以班为单位分别购票，则一共应付1912元；如果两个班联合起来，作为团体购票，则只需付1456元. // (1)列方程组求出两个班各有多少人. // (2)若七年级(1)班全员参加，七年级(2)班有20人不参加此次活动，请你设计一种最省钱的方式来帮他们买票，并说明理由. // (3)你认为是否存在这样的可能：51～100人之间买票的钱数与100人以上买票的钱数相等？如果存在，是多少人与多少人买票钱数相等？')
Q['test6-q23']['pages'][0]['html']=Q['test6-q23']['pages'][0]['html'].replace('</p>','</p>'+table(['购票人数','1～50人','51～100人','100人以上'],[['每人门票价','20元','17元','14元']]),1)
from lxml import etree
from lxml import html as LH
for key,q in Q.items():
 for pg in q['pages']:
  root=LH.fromstring('<main>'+pg['html']+'</main>')
  for p in list(root.xpath('.//p')):
   text=''.join(p.itertext()).strip()
   if re.fullmatch(r'(?:初一数学备课组|如东县栟茶初级中学|栟茶初级中学|第\d+题(?:图)?|\(第\d+题\)|第\d+页[,，]?共4页)',text):p.getparent().remove(p)
  for math in root.xpath('.//*[local-name()="math"]'):
   tokens=math.xpath('.//*[local-name()="mo" or local-name()="mtext"]'); bars=[t for t in tokens if t.text=='|']
   if len(bars)==2 and ',' in ''.join(math.itertext()):bars[0].text='(';bars[1].text=')'
  pg['html']=''.join(etree.tostring(c,encoding='unicode',method='html') for c in root)
 # Explicit metadata stays stable irrespective of subsequent directory movements.
 assert q['source_key'] and q['pages']
from source_coordinate_corrections import apply_coordinate_corrections
apply_coordinate_corrections(m)
(W/'manifest-content.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8')
print('content saved',len(Q))
