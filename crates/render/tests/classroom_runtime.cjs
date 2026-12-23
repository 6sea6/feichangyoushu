// Run with: node classroom_runtime.cjs <playwright-module> <browser-exe> <exported-html>
// Browser regression for the shared classroom runtime, using isolated contexts.
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),{pathToFileURL}=require('node:url');
const {chromium}=require(process.argv[2]);
const resources=path.resolve(__dirname,'../resources/classroom');
const style=fs.readFileSync(path.join(resources,'style.html'),'utf8');
const svg='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="300" height="350"><path d="M10 340 L150 10 L290 340Z" fill="none" stroke="black" stroke-width="2"/></svg>');
function scene(count,lines,id,manual=false){
 const groups=Array.from({length:count},(_,i)=>`<div class="figure-group" data-figure-id="${id}-${i}" data-original="1" ${manual?'':`data-auto-position="lower-right" data-auto-top="350" data-auto-left="${count===1?860:150+i*700}" data-auto-min-left="${86+i*714}" data-auto-right="${count===1?1514:800+i*714}" data-auto-width="320" data-auto-min-scale="${count===1?1:.85}"`} style="left:${manual?1284:150+i*700}px;top:${manual?465:350}px;width:${manual?230:320}px"><img src="${svg}"><div class="figure-caption">图${i+1}</div></div>`).join('');
 return `<!DOCTYPE html>${style}<div id="viewport"><div id="deck" style="left:0;top:0;transform:none"><section id="synthetic" class="slide question text active"><div class="qtext">${Array.from({length:lines},()=>'<p>'+'条件'.repeat(19)+'终</p>').join('')}</div>${groups}</section></div></div><div id="toolbar" style="width:1160px;height:70px"><button>工具栏</button></div><div id="pageCounter">17 / 27 · 本题 2/4</div>`;
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.argv[3]}),context=await browser.newContext({viewport:{width:1600,height:900}}),page=await context.newPage();
 const errors=[];page.on('pageerror',e=>errors.push(e.message));
 async function setup(count,lines,id,manual=false){await page.setContent(scene(count,lines,id,manual));await page.evaluate(policy=>globalThis.MathBankOptionPolicy=policy,require(path.join(resources,'option_policy.json')));
 await page.addScriptTag({path:path.join(resources,'layout.js')});await page.evaluate(async()=>{await document.fonts.ready;await Promise.all([...document.images].map(i=>i.decode()));});}
 const geometry=[];
 const captions=[];
 for(const[count,required,gap]of [[1,3,6],[1,5,4],[2,5,4]]){
  await setup(count,0,'caption-priority');
  const result=await page.evaluate(({required})=>{
   const s=document.querySelector('.slide'),groups=[...s.querySelectorAll('.figure-group')],first=groups[0],im=first.querySelector('img'),before={width:im.getBoundingClientRect().width,height:im.getBoundingClientRect().height,font:getComputedStyle(first.querySelector('.figure-caption')).fontSize};
   for(const g of groups)g.dataset.autoMinScale='1';
   const toolbar=document.getElementById('toolbar');toolbar.style.bottom='auto';toolbar.style.top=(350+first.getBoundingClientRect().height+18-required)+'px';
   MathBankLayout.position(s,true);MathBankLayout.positionCounter(s);
   const after={width:im.getBoundingClientRect().width,height:im.getBoundingClientRect().height,font:getComputedStyle(first.querySelector('.figure-caption')).fontSize};
   const chosen=groups.map(g=>g.dataset.autoCaptionGap),compact=s.classList.contains('auto-compact-figure-text'),diagnostic=MathBankLayout.inspect(s);
   MathBankLayout.position(s,true);const repeated=groups.map(g=>g.dataset.autoCaptionGap);
   return {before,after,chosen,repeated,compact,diagnostic};
  },{required});
  assert.equal(result.diagnostic.passed,true,JSON.stringify(result.diagnostic.issues));assert.equal(result.compact,false);assert.deepEqual(result.after,result.before);
  assert.deepEqual(result.chosen,Array(count).fill(String(gap)));assert.deepEqual(result.repeated,result.chosen);
  if(process.argv[5]){fs.mkdirSync(path.resolve(process.argv[5]),{recursive:true});await page.screenshot({path:path.resolve(process.argv[5],`caption-${count}-${gap}px.png`)});}
  const expanded=await page.evaluate(()=>{const s=document.querySelector('.slide');document.getElementById('toolbar').style.top='817px';MathBankLayout.position(s,true);return [...s.querySelectorAll('.figure-group')].map(g=>getComputedStyle(g.querySelector('.figure-caption')).marginTop)});
  assert.deepEqual(expanded,Array(count).fill('10px'));
  captions.push({count,gap,font_and_image_unchanged:true,normal_spacing_restored:true});
 }
 for(const [count,lines]of [[1,4],[2,5]]){
  const positions=[];
  for(const name of ['renamed-one','different-identity']){
   await setup(count,lines,name);
   const result=await page.evaluate(()=>{const s=document.querySelector('.slide');MathBankLayout.position(s,true);MathBankLayout.positionCounter(s);return {compact:s.classList.contains('auto-compact-figure-text'),diagnostic:MathBankLayout.inspect(s),positions:[...s.querySelectorAll('.figure-group')].map(g=>g.getAttribute('style'))}});
   assert.equal(result.diagnostic.passed,true,JSON.stringify(result.diagnostic.issues));assert.equal(result.compact,true);positions.push(result.positions);
  }
  assert.deepEqual(positions[0],positions[1]);geometry.push({count,identity_independent:true});
 }
 await setup(1,10,'cannot-fit');
 const failed=await page.evaluate(()=>{const s=document.querySelector('.slide');MathBankLayout.position(s,true);return {compact:s.classList.contains('auto-compact-figure-text'),caption:s.querySelector('.figure-group').dataset.autoCaptionGap}});
 assert.equal(failed.compact,false,'Failed compaction must roll back');assert.equal(failed.caption,undefined);
 await setup(1,0,'custom-caption');
 const customGap=await page.evaluate(()=>{const s=document.querySelector('.slide'),g=s.querySelector('.figure-group'),c=g.querySelector('.figure-caption');c.style.marginTop='2px';const toolbar=document.getElementById('toolbar');toolbar.style.bottom='auto';toolbar.style.top=(350+g.getBoundingClientRect().height+15)+'px';MathBankLayout.position(s,true);return getComputedStyle(c).marginTop});
 assert.equal(customGap,'2px','A smaller authored caption margin must not increase');
 await setup(1,0,'manual-caption',true);
 const manual=await page.evaluate(()=>{const s=document.querySelector('.slide'),g=s.querySelector('.figure-group'),before=g.getAttribute('style');MathBankLayout.position(s,true);MathBankLayout.positionCounter(s);return {before,after:g.getAttribute('style'),counter:document.getElementById('pageCounter').getAttribute('style'),diagnostic:MathBankLayout.inspect(s)}});
 assert.equal(manual.after,manual.before);assert.equal(manual.diagnostic.passed,true);assert.ok(manual.counter);
 await setup(2,5,'moved');
 const moved=await page.evaluate(()=>{const s=document.querySelector('.slide'),g=s.querySelector('.figure-group');g.dataset.autoPositioned='1';g.dataset.autoLastLeft='0';g.dataset.autoLastTop='350';g.dataset.autoLastWidth='320';const before=g.getAttribute('style');MathBankLayout.position(s,true);return {same:g.getAttribute('style')===before,compact:s.classList.contains('auto-compact-figure-text')}});
 assert.equal(moved.same,true);assert.equal(moved.compact,false);
 // Card-directory layout diagnostics: pass on dynamic 4x5 & 5x7 2-line & 3-digit numbers, catch overflow/wrap/touch/bounds.
 const cardScene=(gridStyle,cards,groupAttr='')=>`<!DOCTYPE html>${style}<div id="viewport"><div id="deck" style="left:0;top:0;transform:none"><section id="dir-syn" class="slide directory card-directory active"${groupAttr}><div class="dir-head"><h1>合成目录</h1></div><div class="card-grid"${gridStyle?` style="${gridStyle}"`:''}>${cards.map(([no,t])=>`<button class="card" data-jump="x"><div class="card-no">${no}</div><div class="card-title">${t}</div></button>`).join('')}</div></section></div></div><div id="toolbar" style="width:1160px;height:70px"><button>工具栏</button></div>`;
 const dirResults=[];
 for(const [name,gridStyle,cards,groupAttr] of [
  ['4x5_17','--card-cols:4;--card-height:98px;--card-gap-y:12px;--card-gap-x:16px;--card-pad-y:8px;--card-pad-x:14px;--card-gap:10px;--card-font:30px;--card-no-font:26px;--card-no-width:36px',Array.from({length:17},(_,i)=>[String(i+1).padStart(2,'0'),`第${i+1}周周末作业`]),' data-group-id="weekend-homework"'],
  ['5x7_35_two_line','--card-cols:5;--card-height:72px;--card-gap-y:8px;--card-gap-x:14px;--card-pad-y:4px;--card-pad-x:11px;--card-gap:8px;--card-font:24px;--card-no-font:22px;--card-no-width:44px',Array.from({length:35},(_,i)=>[String(i+66),`第十四章整式乘法专题${i+1}`]),''],
 ]){
  await page.setContent(cardScene(gridStyle,cards,groupAttr));
  await page.evaluate(policy=>globalThis.MathBankOptionPolicy=policy,require(path.join(resources,'option_policy.json')));
  await page.addScriptTag({path:path.join(resources,'layout.js')});
  await page.evaluate(async()=>{await document.fonts.ready;});
  const diag=await page.evaluate(()=>MathBankLayout.inspect(document.querySelector('.slide')));
  assert.equal(diag.passed,true,name+': '+JSON.stringify(diag.issues));
  dirResults.push({name,passed:diag.passed});
 }
 // Negative diagnostic checks: overflow, out-of-bounds, and small touch target must fail.
 await page.setContent(cardScene('--card-cols:5;--card-height:36px;--card-gap-y:8px;--card-gap-x:14px;--card-pad-y:8px;--card-pad-x:11px;--card-gap:8px;--card-font:30px;--card-no-font:28px;--card-no-width:30px',[['100','超长标题溢出测试内容超长标题溢出测试内容']]));
 await page.evaluate(policy=>globalThis.MathBankOptionPolicy=policy,require(path.join(resources,'option_policy.json')));
 await page.addScriptTag({path:path.join(resources,'layout.js')});
 await page.evaluate(async()=>{await document.fonts.ready;});
 const badDir=await page.evaluate(()=>MathBankLayout.inspect(document.querySelector('.slide')));
 assert.equal(badDir.passed,false,'Overflowing/tiny card must fail inspect');
 const badReasons=new Set(badDir.issues.map(i=>i.reason));
 assert.ok(badReasons.has('card_touch_target_too_small'),JSON.stringify(badDir.issues));
 assert.ok(badReasons.has('card_text_outside_button')||badReasons.has('card_item_overflow'),JSON.stringify(badDir.issues));
 await context.close();
 // Save a real exported page with an original, a copy and a legacy missing copy.
 const original=await browser.newContext({viewport:{width:1366,height:768},acceptDownloads:true}),p=await original.newPage();
 await p.goto(pathToFileURL(path.resolve(process.argv[4])).href);await p.waitForFunction(()=>!!window.courseware);
 const clock=p.locator('#clockBtn');
 assert.equal(await clock.getAttribute('aria-pressed'),'false');
 const initialWidth=(await clock.boundingBox()).width;
 await clock.click();
 const first=await clock.textContent();
 assert.match(first,/^\d{2}:\d{2}:\d{2}$/);
 await p.waitForFunction(first=>document.querySelector('#clockBtn').textContent!==first,first);
 assert.equal((await clock.boundingBox()).width,initialWidth);
 await p.reload();await p.waitForFunction(()=>!!window.courseware);
 assert.equal(await clock.getAttribute('aria-pressed'),'true');
 const chosen=await p.evaluate(async()=>{for(const[id,m]of Object.entries(courseware.data.pages)){if(m.kind!=='question')continue;courseware.goTo(id);await courseware.inspectLayout();if(document.querySelector('.slide.active .figure-group'))return id;}});
 const g=p.locator('.slide.active .figure-group').first();await g.click();await g.locator('[data-act="copy"]').click();
 const before=await p.locator('.slide.active .figure-group').count();assert.ok(before>=2);
 await p.evaluate(()=>{const g=document.createElement('div');g.className='figure-group';g.dataset.original='0';g.dataset.figureId='missing-legacy-copy';g.style.cssText='left:90px;top:500px;width:200px';g.innerHTML='<img data-course-asset="not-a-known-resource">';document.querySelector('.slide.active').appendChild(g)});
 const event=p.waitForEvent('download');await p.locator('#exportBtn').click();const download=await event;
 const dir=fs.mkdtempSync(path.join(require('node:os').tmpdir(),'math-classroom-runtime-')),saved=path.join(dir,'saved.html');await download.saveAs(saved);
 const fresh=await browser.newContext({viewport:{width:1366,height:768}}),reopened=await fresh.newPage();
 await reopened.goto(pathToFileURL(saved).href+'#page='+encodeURIComponent(chosen));await reopened.waitForFunction(()=>!!window.courseware);await reopened.evaluate(()=>courseware.inspectLayout());
 const restored=await reopened.evaluate(()=>({images:[...document.querySelectorAll('.slide.active .figure-group img')].map(i=>i.complete&&i.naturalWidth>0),missing:!!document.querySelector('[data-figure-id="missing-legacy-copy"]')}));
 assert.equal(await reopened.locator('#clockBtn').getAttribute('aria-pressed'),'true');
 await reopened.locator('#clockBtn').click();assert.equal(await reopened.locator('#clockBtn').textContent(),'时钟');
 assert.equal(restored.images.length,before);assert.ok(restored.images.every(Boolean));assert.equal(restored.missing,false);
 await fresh.close();await original.close();await browser.close();assert.deepEqual(errors,[]);
 const resolved=fs.realpathSync(dir),tempRoot=fs.realpathSync(require('node:os').tmpdir());
 assert.equal(path.dirname(resolved),tempRoot);assert.ok(path.basename(resolved).startsWith('math-classroom-runtime-'));
 fs.rmSync(resolved,{recursive:true,force:true});console.log(JSON.stringify({captions,geometry,dirResults,badReasons:[...badReasons],rollback:true,manual_geometry:true,moved_geometry:true,original_and_copy_reopened:true,missing_legacy_copy_skipped:true}));
})().catch(e=>{console.error(e);process.exit(1)});
