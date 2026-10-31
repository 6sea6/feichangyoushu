exec((__import__('pathlib').Path(__file__).parent/'finalize_content.py').read_text(encoding='utf-8').split('from lxml import etree')[0])
setq('test4-q21','（本题满分11分）为提高学生的网络认知，筹备“工业互联网”研学活动，请专家作主题报告. // 【收集数据】为了解学生的研学意向，在随机抽取的部分学生中下发调查问卷. // “工业互联网”主题日学生研学意向调查问卷：请选择您的研学意向，并在其后“□”内打“√”（每名同学必选且只能选择其中一项）.A.数字孪生□　B.人工智能□　C.应用5G□　D.工业机器人□　E.区块链□ // 【整理数据】所有问卷全部收回且有效，根据调查数据绘制成两幅不完整的统计图. // 【分析数据】请根据统计图提供的信息，解答下列问题：(1)求本次调查所抽取的学生人数，并直接补全条形统计图；(2)求扇形统计图中领域“E”对应扇形的圆心角的度数. // 【做出决策】请合理安排报告，补全活动日程表. // (3)学校有600名学生参加本次活动，其中选择聆听B、D的报告学生各有多少？ // (4)在确保听取报告的每名学生都有座位的情况下，请你合理安排B、D两场报告，补全此次活动日程表.')
Q['test4-q21']['pages'][0]['html']+=table(['“工业互联网”主题日活动日程表','1号多功能厅（200座）','2号多功能厅（100座）'],[['8:00—9:30','E','A'],['10:00—11:30','C','①'],['13:00—14:30','②','设备检修暂停使用']])
setq('test4-q23','（本题满分12分）某古镇为发展旅游产业，助力乡村振兴，决定在“五一”期间对团队（人数均不少于10）旅游实行门票特价优惠活动，价格如表. // 现有甲、乙两个团队共102人，计划利用“五一”假期到该古镇旅游，其中甲团队不足50人，乙团队多于50人. // (1)如果两个团队分别购票，一共应付5580元，问甲、乙团队各有多少人？ // (2)如果两个团队联合起来作为一个“大团队”购票，比两个团队各自购票节省费用不低于1200元，问甲团队至少有多少人？')
Q['test4-q23']['pages'][0]['html']=Q['test4-q23']['pages'][0]['html'].replace('</p>','</p>'+table(['购票人数m（人）','10≤m≤50','51≤m≤100','m>100'],[['每人门票价（元）','60','50','40']]),1)
setq('test7-q22','（本小题12分）某社区计划组织居民外出参加一场大型公益活动，需要租车接送参与者，社区工作人员收集了以下租车信息： // 信息1：豪华大巴载客量为50人，普通中巴载客量为30人，若租用3辆豪华大巴和6辆普通中巴则花费3600元；若租用6辆豪华大巴和3辆普通中巴则花费4050元. // 信息2：本次活动预计有460名居民参加，租车费用预算为4900元，且租用的汽车总数为10辆. // 请完成以下任务：【任务1】请计算一辆豪华大巴和一辆普通中巴的租金分别为多少元？ // 【任务2】要控制租车费用在预算范围内，在确保所有参加活动的居民能够一次性送达且不超载的前提下，请列出所有可行的租车方案并找出最省钱的方案.')
# Repair two square-root context descriptions without changing their questions.
q=Q['test5-q20']; b=q['pages'][0]['html']
from lxml import html as LH, etree
root=LH.fromstring('<main>'+b+'</main>')
for math in root.xpath('.//*[local-name()="math"]'):
 text=''.join(math.itertext())
 if text=='2' and '边长为' in ''.join(math.itersiblings(preceding=True)) if False else False:pass
# The two phrases are authored afresh to retain native editable radicals.
setq('test5-q20',r'（本小题10分）【阅读理解】在数学学习中，我们常常借助由边长为1的小正方形组成的网格来解决问题，并把由格点（小正方形的顶点）组成的正方形称为格点正方形，图①是由四个边长为1的小正方形组成的网格，容易发现格点正方形ABCD的面积为2，则这个格点正方形的边长为$\sqrt2$. // 【问题解决】(1)图②是由9个小正方形网格组成的图形，那么格点正方形EFGH的面积______，边长EH=______. // (2)在由16个小正方形组成的网格图③中，画出边长为$\sqrt8$的格点正方形. // (3)以小正方形的边长作为1个单位画数轴，将图②中点F放在数1处，以F为圆心、FG为半径画圆，与数轴交于点M，点M表示的数为______.')
for q in Q.values():
 for pg in q['pages']:
  root=LH.fromstring('<main>'+pg['html']+'</main>')
  for p in list(root.xpath('.//p')):
   t=''.join(p.itertext()).strip()
   if re.fullmatch(r'(?:初一数学备课组|如东县栟茶初级中学|栟茶初级中学|第\d+题(?:图)?|\(第\d+题\)|第\d+页[,，]?共4页)',t):p.getparent().remove(p)
  for math in root.xpath('.//*[local-name()="math"]'):
   bars=[t for t in math.iter() if t.text=='|']
   if len(bars)==2 and ',' in ''.join(math.itertext()):bars[0].text='(';bars[1].text=')'
  pg['html']=''.join(etree.tostring(c,encoding='unicode',method='html') for c in root)
(W/'manifest-content.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8')
bad={q['id']:[c for pg in q['pages'] for c in pg['html'] if c=='\ufffd' or 0xe000<=ord(c)<=0xf8ff or ord(c)<32 and c not in '\n\r\t'] for q in Q.values()}
bad={k:v for k,v in bad.items() if v}
(W/'content-check.json').write_text(json.dumps({'questions':len(Q),'originals':len(m['originals']),'unresolved_characters':bad,'scope':'source inventory, editable content, identity and catalog only; no import/export tests'},ensure_ascii=False,indent=2),encoding='utf-8')
print('unresolved characters',bad)
