const assert=require('node:assert/strict');
const test=require('node:test');
const fs=require('node:fs');
const layout=require('../../crates/render/resources/classroom/layout.js');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
test('safe-area search uses right-hand whitespace and respects footer and other figures',()=>{
 const text={left:86,right:1100,top:300,bottom:700};
 const footer={left:200,right:1400,top:826,bottom:890};
 const result=layout.candidate(340,340,870,350,86,1514,[text,footer],18);
 assert.ok(result&&result.left>=1118&&result.top===350);
 assert.equal(layout.overlaps(result,text,18),false);
 assert.equal(layout.candidate(340,340,870,350,86,1514,[{left:0,right:1600,top:90,bottom:900}],18),null);
 assert.equal(layout.candidate(340,340,870,350,86,1514,[text,{left:1100,right:1600,top:300,bottom:800}],18),null);
});
test('the actual skill audit accepts paragraph whitespace but rejects real text overlap',async()=>{
 const source=fs.readFileSync('C:/Users/MSI-NB/.codex/skills/create-touch-math-courseware/scripts/audit.cjs','utf8');
 const match=source.match(/const issues=await p\.evaluate\((\(\)=>\{[\s\S]*?return errors\})\);issues\.forEach/);assert.ok(match);
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{
  const page=await browser.newPage({viewport:{width:1600,height:900}});
  await page.setContent(`<style>body{margin:0}.slide{position:relative;width:1600px;height:900px}.qtext{position:absolute;left:86px;top:108px;width:1428px;min-height:572px;font:35px serif}.figure-group{position:absolute;left:1120px;top:350px;width:340px;height:340px;background:white}.figure-group img{width:320px;height:320px}#toolbar{position:fixed;left:300px;top:826px;height:60px;width:1000px}#pageCounter{position:absolute;left:1515px;top:778px}.back-link{position:absolute;left:86px;top:725px;width:118px;height:52px}</style><section class="slide active" id="p"><div class="qtext">short text</div><div class="figure-group"><img src="data:image/svg+xml;base64,${Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20"/></svg>').toString('base64')}"></div><button class="jump back-link">back</button></section><div id="toolbar"></div><span id="pageCounter">1 / 1</span><script>window.courseware={current:'p',data:{pages:{p:{kind:'question',counter:'1 / 1'}}}};</script>`);
  await page.locator('img').evaluate(img=>img.decode());
  const check=()=>page.evaluate('('+match[1]+')()');
  assert.deepEqual(await check(),[]);
  await page.addScriptTag({path:require('node:path').resolve(__dirname,'../../crates/render/resources/classroom/layout.js')});
  const before=await page.evaluate(()=>MathBankLayout.inspect(document.querySelector('.slide')));
  await page.evaluate(()=>{const s=document.querySelector('.slide');s.id='different-page';s.dataset.questionId='unrelated-question';s.querySelector('.figure-group').dataset.figureId='different-figure';courseware.data.pages[s.id]=courseware.data.pages[courseware.current];courseware.current=s.id;});
  const after=await page.evaluate(()=>MathBankLayout.inspect(document.querySelector('.slide')));
  assert.deepEqual(after.issues,before.issues);
  const box=f=>({left:f.left,top:f.top,right:f.right,bottom:f.bottom});assert.deepEqual(after.figures.map(box),before.figures.map(box));

  await page.locator('.figure-group').evaluate(g=>{g.style.left='100px';g.style.top='110px'});
  assert.ok((await check()).includes('figure overlaps text'));
  await page.locator('.figure-group').evaluate(g=>{g.style.left='1120px';g.style.top='750px'});
  assert.ok((await check()).includes('figure overlaps footer control'));
 }finally{await browser.close();}
});
