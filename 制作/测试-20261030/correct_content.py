from pathlib import Path
import json,re,html
from latex2mathml.converter import convert
W=Path(__file__).parent
m=json.loads((W/'manifest-draft.json').read_text(encoding='utf-8'))
Q={q['id']:q for l in m['chapters'][0]['lessons'] for s in l['sections'] for q in s['questions']}
def H(t):
 out=[]
 for i,v in enumerate(t.split('$')):
  out.append(convert(v) if i%2 else html.escape(v).replace('。','.'))
 return ''.join(out)
def setq(key,text):
 q=Q[key];pg=q['pages'][0] if q['pages'] else {'id':key+'-p1','layout':'text','figures':[]}
 parts=text.split(' // ');pg['html']=''.join('<p>'+H(v)+'</p>' for v in parts);q['pages']=[pg]
# Human source review corrections. These are content corrections confined to this batch.
texts=r'''
test3-q10 在平面直角坐标系$xOy$中，对于任意一点$P(x,y)$的“绝对距离”，给出如下定义：若$|x|\ge|y|$，则点$P$的“绝对距离”为$|x|$；若$|x|<|y|$，则点$P$的“绝对距离”为$|y|$.例如：点$P(-4,1)$，因为$|-4|>|1|$，所以点$P(-4,1)$的“绝对距离”为$|-4|=4$.当点$P(x,y)$的“绝对距离”为2时，所有满足条件的点$P$组成的图形为（▲）
test1-q23 （本小题12分）如图，在平面直角坐标系$xOy$中，三角形$ABC$三个顶点的坐标分别是$A(4,2)$，$B(1,0)$，$C(5,-3)$，三角形$ABC$中任意一点$P(x_0,y_0)$，经平移后对应点为$P'(x_0-6,y_0+2)$，将三角形$ABC$作同样的平移得到三角形$A'B'C'$，点$A$，$B$，$C$的对应点分别为$A'$，$B'$，$C'$. // (1)点$A'$的坐标为______； // (2)①画出三角形$A'B'C'$；②写出三角形$A'B'C'$的面积______. // (3)若点$D$在$x$轴上且$\triangle ABD$的面积为3，求点$D$的坐标.
test1-q1 在下列各数中：$3.\dot1\dot4$、$\sqrt[3]{9}$、$\sqrt{0.04}$、$\frac{\pi}{2}$、$\frac27$、2.10100100…（它的位数无限，且相邻两个“1”之间的“0”依次增加1个），无理数的个数为（　　）. // A. 2　　B. 3　　C. 4　　D. 5
test1-q5 秦兵马俑的发现被誉为“世界第八大奇迹”，兵马俑的眼睛到下巴的距离与头顶到下巴的距离之比约为$\frac{\sqrt5-1}{2}$，下列估算正确的是（　　）. // A. $0<\frac{\sqrt5-1}{2}<\frac25$；B. $\frac25<\frac{\sqrt5-1}{2}<\frac12$；C. $\frac12<\frac{\sqrt5-1}{2}<1$；D. $\frac{\sqrt5-1}{2}>1$
test1-q8 已知某铁路隧道长为1500米.有一列火车匀速从隧道通过，从车头进入隧道到车尾驶出隧道，共用时1分钟，其中火车全身都在隧道里的时间是40秒.若设火车的长为$x$米，火车的速度为$y$米/秒，则可列方程组为（　　）. // A. $\begin{cases}1500+2x=60y\\1500-2x=40y\end{cases}$；B. $\begin{cases}1500+x=60y\\1500-x=40y\end{cases}$ // C. $\begin{cases}1500+x=60y\\1500-2x=40y\end{cases}$；D. $\begin{cases}1500+2x=60y\\1500-x=40y\end{cases}$
test1-q9 已知关于$x,y$的方程组$\begin{cases}x+y=2a+3\\x-y=1\end{cases}$中，$x,y$均大于0.若$a$与正数$b$的和为3，则$a-b$的取值范围是（　　）. // A. $-7<a-b<3$　B. $-7<a-b\le3$　C. $-5<a-b<3$　D. $-5<a-b\le3$
test1-q11 比较大小：$\sqrt[3]{-25}$ ______ $-3$（填“>”或“<”）.
test1-q16 对于实数$x_0$、$d$（其中$d>0$），不等式$x_0-d<x<x_0+d$的解集构成“$x_0$的$d$邻域”. // (1)不等式$|x+3|<2$的解集构成“______的______邻域”； // (2)不等式$A$的解集构成“$a+1$的2邻域”，不等式$B$的解集构成“2的1邻域”，若由$A$、$B$组成的不等式组的解集构成“$\left(\frac a2+2\right)$的$\left(\frac a2+1\right)$邻域”，则$a$的取值范围是______.
test1-q17 （本小题10分）计算： // (1)$(-1)^{20}-\sqrt{25}-\sqrt[3]{-27}-|2-\sqrt3|$； // (2)$-2^2+\sqrt[3]{-64}+\sqrt{(-2)^2}-|1-\sqrt2|$.
test1-q18 （本小题8分）解不等式组$\begin{cases}\frac{x-3}{-2}\ge x-2\\2x-4>-8\end{cases}$，并写出它的最大整数解.
test1-q19 （本小题10分）上数学课时，陈老师让同学们解一道关于$x,y$的方程组$\begin{cases}ax+3y=-5\quad①\\2x-by=14\quad②\end{cases}$，并请小方和小龙两位同学到黑板上板演.可是小方同学看错了方程①中的$a$，得到方程组的解为$\begin{cases}x=3\\y=2\end{cases}$；小龙同学看错了方程②中的$b$，得到方程组的解为$\begin{cases}x=-2\\y=-1\end{cases}$.请你按正确的$a,b$的值求出原方程组的解.
test1-q25 （本小题14分）在平面直角坐标系中，$A(0,m)$，$B(n,0)$，$C(m,-6n)$，且$\sqrt{5-m}+\sqrt{n+1}=0$. // (1)填空：$m=$______，$n=$______； // (2)如图(1)，平移线段$AB$至$CD$的位置，使$A$点的对应点是点$C$，$B$点的对应点是点$D$，连接$AD$、$OD$，直线$AD$交$x$轴于点$P$，求点$D$与点$P$的坐标； // (3)如图(2)，连接$OC$，点$T$是$x$轴正半轴上一点，当$AT$把四边形$ABTC$的面积分为$2:1$的两部分时，求$TB$的长.
test2-q5 若$\begin{cases}x=2\\y=-1\end{cases}$是方程$mx-y=3$的一组解，则$m$的值为（　　）. // A. $-3$　B. 1　C. 2　D. 3
test2-q11 比较大小：$\sqrt{10}$ ______ 3（填“>”“<”或“=”）.
test2-q15 不等式组$\begin{cases}x-3>-1\\x>m-4\end{cases}$的解集是$x>2$，则$m$的取值范围是______.
test2-q17 （本小题10分） // (1)计算：$\sqrt{16}+\sqrt[3]{-64}+|\sqrt3-1|$； // (2)解方程组$\begin{cases}3x-y=5\quad①\\5x+2y=23\quad②\end{cases}$.
test2-q18 （本小题8分）$x$取哪些整数值时，不等式$6x+2<3(x-1)$与$3+x>\frac12x+1$都成立？
test3-q2 下列各数是无理数的是（　　）. // A. $\sqrt[3]{64}$　B. 3.1415926　C. $\frac56$　D. $\sqrt{15}$
test3-q3 下面四组数值中，是二元一次方程$x+y=3$的解的是（　　）. // A. $\begin{cases}x=-3\\y=0\end{cases}$；B. $\begin{cases}x=1\\y=2\end{cases}$；C. $\begin{cases}x=2\\y=2\end{cases}$；D. $\begin{cases}x=3\\y=1\end{cases}$
test3-q4 下列计算正确的是（　　）. // A. $\sqrt[3]{-8}=2$；B. $\sqrt{(-3)^2}=-3$；C. $2\sqrt5+3\sqrt5=5\sqrt5$；D. $(\sqrt2+1)^2=3$
test3-q5 已知$x,y$满足方程组$\begin{cases}x+6y=9\\3x-2y=3\end{cases}$，则$x+y$的值为（　　）. // A. 9　B. 7　C. 5　D. 3
test3-q6 点$A,B,C$都在数轴上，其中点$A,B$对应的两个实数分别为1、$\sqrt2$，且点$A$是线段$CB$的中点，则点$C$表示的数是（　　）. // A. $2-\sqrt2$　B. $\sqrt2-1$　C. $1-\sqrt2$　D. $2\sqrt2-2$
test3-q11 比较大小：5 ______ $\sqrt{26}$（填“>”或“<”）.
test3-q13 $\sqrt{16}$的平方根是______.
test3-q15 若关于$x,y$的二元一次方程组$\begin{cases}ax+y=b\\cx-y=d\end{cases}$的解是$\begin{cases}x=3\\y=-2\end{cases}$，则关于$x,y$的方程组$\begin{cases}ax-2y=2a+b\\cx+2y=2c+d\end{cases}$的解是______.
test3-q17 （本小题10分）计算： // (1)$(\sqrt3-3\sqrt2)-(\sqrt2-2\sqrt3)$； // (2)$\sqrt{25}+\sqrt[3]{-64}-|1-\sqrt2|$.
test3-q18 （本小题10分）解方程组： // (1)$\begin{cases}y=2x+5\\4x-y=-7\end{cases}$； // (2)$\begin{cases}4x-5y=17\\4x+7y=5\end{cases}$.
test4-q1 下列各数中：$\frac\pi2$，$3.\dot7$，0.20200200…（每两个2之间0的个数逐次增加1个），$\frac{11}{7}$，$-\sqrt8$，$\sqrt9$，无理数的个数为（　　）. // A. 2　B. 3　C. 4　D. 5
test4-q11 比较大小：$\frac2{\sqrt2}$ ______ $\frac3{\sqrt3}$（填“>”“<”或“=”）.
test4-q17 （本题满分10分） // (1)$\sqrt{36}-|2-\sqrt3|+\sqrt[3]{-8}-\sqrt{(-2)^2}$； // (2)$\begin{cases}4x-5y=17\\4x+7y=5\end{cases}$.
test4-q18 （本题满分8分）解不等式组$\begin{cases}8+3(x-2)\ge x\\\frac{2x+1}{3}>x-1\end{cases}$，并写出它的所有整数解.
test4-q19 （本题满分10分）已知关于$x,y$的方程组$\begin{cases}x+2y=a\\x-4y=4a\end{cases}$. // (1)若方程组的解也是方程$3x+2y=10$的一个解，求$a$的值； // (2)若方程组的解满足$x-y>5$，求$a$的取值范围.
test5-q2 在实数：3.14159，$\sqrt[3]{64}$，1.010010001…，$\frac{\sqrt3}{2}$，$4.\dot2\dot1$，$\frac{22}{7}$中，无理数有（　　）. // A. 1个　B. 2个　C. 3个　D. 4个
test5-q3 下列方程中，是二元一次方程的是（　　）. // A. $2x-3y=4$；B. $5xy+6=0$；C. $\frac1x+7y=8$；D. $9x=y-10z$
test5-q4 下列各式中，正确的是（　　）. // A. $\sqrt4=\pm2$；B. $\pm\sqrt{25}=5$；C. $\sqrt[3]{-27}=-3$；D. $\sqrt{(-3)^2}=-3$
test5-q7 $\sqrt{81}$的平方根是（　　）. // A. $\pm3$　B. 3　C. $\pm9$　D. 9
test5-q11 已知$\begin{cases}x=3\\y=1\end{cases}$是方程$ax+y=7$的一个解，那么常数$a$的值是______.
test5-q12 “如果$a,b$都是无理数，那么$2a+b$也是无理数”是假命题.请举一个反例，比如：$a=\sqrt7$，$b=$______.
test5-q13 已知$\sqrt{3.456}\approx1.859$，$\sqrt{34.56}\approx5.879$，则$\pm\sqrt{345600}\approx$______.
test5-q17 （本小题10分）计算： // (1)$(\sqrt2+3\sqrt5)-(2\sqrt2-\sqrt5)$； // (2)$\sqrt[3]{-8}+\sqrt9-|2-\sqrt5|$.
test5-q18 （本小题10分）解方程组： // (1)$\begin{cases}x-y=13\\x=6y-7\end{cases}$； // (2)$\begin{cases}3x+2y=12\\4(x-y)+3y=5\end{cases}$.
test6-q1 下列四个数中，属于无理数的是（　　）. // A. $\sqrt9$　B. 0　C. $\frac{\sqrt2}{2}$　D. $\frac13$
test6-q2 已知$\begin{cases}x=2\\y=-1\end{cases}$是二元一次方程$y-kx=7$的解，则$k$的值是（　　）. // A. 2　B. $-2$　C. 4　D. $-4$
test6-q4 关于$x,y$的二元一次方程组$\begin{cases}y=x+3\\2x-y=5\end{cases}$，用代入法消去$y$后所得到的方程，正确的是（　　）. // A. $2x-x+3=5$；B. $2x+x-3=5$；C. $2x+x+3=5$；D. $2x-x-3=5$
test6-q9 若方程组$\begin{cases}a_1x+b_1y=c_1\\a_2x+b_2y=c_2\end{cases}$的解是$\begin{cases}x=-3\\y=4\end{cases}$，则方程组$\begin{cases}3a_1x+2b_1y=a_1-c_1\\3a_2x+2b_2y=a_2-c_2\end{cases}$的解是（　　）. // A. $\begin{cases}x=-3\\y=4\end{cases}$；B. $\begin{cases}x=-1\\y=\frac43\end{cases}$；C. $\begin{cases}x=-\frac23\\y=2\end{cases}$；D. $\begin{cases}x=\frac43\\y=-2\end{cases}$
test6-q10 如图，在平面直角坐标系中，动点$A$从$A(1,0)$出发，向上运动1个单位长度到达点$B(1,1)$，分裂为两个点，分别向左、右运动到点$C(0,2)$、$D(2,2)$，此时称动点$A$完成第一次跳跃；再分别从$C,D$点出发，每个点重复上面的运动，到达点$G(-1,4)$、$H(1,4)$、$I(3,4)$，此时称动点$A$完成第二次跳跃；依此规律跳跃下去，动点$A$完成第2024次跳跃时，最右边一个点的坐标是（　　）. // A. $(2025,4048)$　B. $(2025,2^{2025})$　C. $(2024,4046)$　D. $(2024,2^{2024})$
test6-q12 已知$5+\sqrt{11}$的整数部分为$m$，则$m=$______.
test6-q14 已知$x,y$为实数，其中$\sqrt{x-2}+(y+3)^2=0$，则$y^x$是______.
test6-q15 已知实数$m,n$满足$m+n=3$，且满足关于$m,n$的二元一次方程组$\begin{cases}3m+2n=7k-4\\2m+3n=-2\end{cases}$，则$k=$______.
test6-q17 计算： // (1)$\sqrt{25}+\sqrt[3]{-64}-\sqrt{(-3)^2}$； // (2)$\sqrt[3]{-27}+\sqrt{49}-\sqrt2+|1-\sqrt2|$.
test6-q18 解方程（组）： // (1)$-4(x+1)^2+4=-96$； // (2)$\begin{cases}2x+5y=-4\\5x+2y=11\end{cases}$.
test6-q21 在平面直角坐标系中，对于点$A(x,y)$，若点$B$的坐标为$(x+ay,ax+y)$，则称点$B$是点$A$的$a$级点.例如：点$A(-2,6)$的$\frac12$级点为$B(-2+\frac12\times6,\frac12\times(-2)+6)$，即点$B$的坐标为$(1,5)$. // (1)已知点$C(-1,5)$的3级点是点$D$，则点$D$的坐标为______； // (2)已知点$M(m-1,2m)$的“$-3$级点”为点$F$，且$F$在$y$轴上，求$m$的值.
test6-q22 已知方程组$\begin{cases}2x+5y=-26\\ax-by=-4\end{cases}$和方程组$\begin{cases}3x-5y=36\\bx+ay=-8\end{cases}$的解相同，求$(2a+b)^{2005}$的值.
test6-q24 如图(1)(2)，在平面直角坐标系中，点$A(0,a)$、$B(b,0)$在坐标轴上，且满足$\sqrt{2-a}+|3a-2b|=0$，点$C(4,4)$在第一象限的角平分线上. // (1)直接写出下列点的坐标：点$A$______，点$B$______； // (2)在坐标轴上是否存在点$P$，使得直线$PC$把四边形$OACB$分成面积比为$1:4$的两部分.若存在，求出点$P$的坐标；若不存在，请说明理由.
test7-q4 如图，数轴上表示$\sqrt2$的点是（　　）. // A. 点$A$　B. 点$B$　C. 点$C$　D. 点$D$
test7-q5 在实数3.14，$-\sqrt3$，$\sqrt4$，$\sqrt[3]9$，$\frac\pi2$中，无理数共有（　　）. // A. 1个　B. 2个　C. 3个　D. 4个
test7-q6 不等式组$\begin{cases}x+1>0\\x-2\le0\end{cases}$的解集在数轴上表示正确的是（　　）.
test7-q7 一辆匀速行驶的汽车在11:20距离$A$地50km，要在12:00之前驶过$A$地，设车速为$x$km/h，根据题意可列不等式为（　　）. // A. $\frac23x\ge50$　B. $\frac23x\le50$　C. $\frac23x>50$　D. $\frac23x<50$
test7-q8 已知二元一次方程组$\begin{cases}x+y=1\\*\end{cases}$的解是$\begin{cases}x=-1\\y=a\end{cases}$，则*表示的方程可能是（　　）. // A. $x-y=-3$　B. $x+y=4$　C. $2x-y=-3$　D. $2x+3y=-4$
test7-q9 大、中、小三个正方形摆放如图所示，若大正方形的面积为5，小正方形的面积为1，则中正方形$ABCD$的边长不可能是（　　）. // A. $\sqrt3$　B. 3　C. $\sqrt2$　D. 2
test7-q16 关于$x,y$的方程组$\begin{cases}3x+y=k+1\\x+3y=3\end{cases}$，用含$k$的式子表示$x-y=$______；若$2<k<4$，令$t=x-y$，则$t$的取值范围是______.
test7-q17 （本小题10分）计算： // (1)$\sqrt{144}-\sqrt{25}+\sqrt9$； // (2)$\sqrt[3]{27}-\sqrt{(-3)^2}-|2-\sqrt3|$.
test7-q18 （本小题5分）解方程组$\begin{cases}3x-y=5\\5x+2y=12\end{cases}$.
test7-q19 （本小题8分）解不等式组$\begin{cases}-(x-1)>3\quad①\\\frac{1+2x}{3}>x-1\quad②\end{cases}$，并将解集表示在数轴上.
'''
for line in texts.strip().splitlines():
 key,t=line.split(' ',1);setq(key,t)
from source_coordinate_corrections import apply_coordinate_corrections
apply_coordinate_corrections(m)
(W/'manifest-content.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8')
print('manual full-body corrections',len(texts.strip().splitlines()))
