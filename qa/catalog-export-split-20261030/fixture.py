from pathlib import Path
import json
W=Path('qa/catalog-export-split-20261030').resolve();lessons=[];paths={}
for letter,title in [('a','合成练习甲'),('b','合成练习乙')]:
 sec=letter+'-s';qs=[]
 for n in [1,2]:
  ident=f'{letter}-q{n}';text=f'{title}专属条件{n}，求下列式子的值.'
  qs.append({'id':ident,'number':str(n),'source_key':'course:catalog-split:'+ident,'question_type':'解答题','sources':[{'file':'独立合成资料','page':1}],'pages':[{'id':ident+'-p1','html':'<p>'+text+'<math><mn>'+str(n)+'</mn><mo>+</mo><mn>2</mn></math></p>','layout':'text','figures':[]}]})
 lessons.append({'id':letter,'title':title,'sections':[{'id':sec,'title':'解答题','questions':qs}]})
 paths[sec]=[{'id':'split','kind':'course','title':'合成课程'},{'id':'ch','kind':'chapter','title':'合成章'},{'id':letter,'kind':'lesson','title':title},{'id':sec,'kind':'section','title':'解答题'}]
m={'id':'catalog-split-smoke','title':'两课时合成验证','chapters':[{'id':'ch','title':'合成章','lessons':lessons}],'catalog':{'source':{'id':'original','title':'合成来源'},'paths':paths},'originals':[]}
(W/'manifest.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8');(W/'assets.json').write_text('[]',encoding='utf-8')
