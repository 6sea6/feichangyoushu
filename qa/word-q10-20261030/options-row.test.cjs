const assert=require('node:assert/strict'),path=require('node:path');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const geometry=require('../../crates/render/resources/classroom/layout.js');
 assert(geometry.candidate(1305.0000567768898,337,147.49999666018297,347,147.49999666018297,1452.5000534370727,[],18));
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{
  const page=await browser.newPage({viewport:{width:1600,height:900}});
  const render=async(count,long)=>{
   await page.setContent(`<style>body{margin:0}.slide{position:relative;width:1600px;height:900px}.qtext{position:absolute;left:86px;top:110px;width:1428px;font:35px/1.6 serif}.figure-group{position:absolute;top:285px;width:240px;height:240px}#toolbar{position:absolute;left:300px;top:820px;width:1000px;height:60px}</style><section class="slide active" id="any-id"><div class="qtext">${'一段连续条件'.repeat(long)}</div>${Array.from({length:count},(_,i)=>`<div class="figure-group option-figure" data-figure-id="random-${i}" data-auto-position="options-row" data-auto-top="285" style="left:${200+i*300}px"></div>`).join('')}</section><div id="toolbar"></div>`);
   await page.addScriptTag({path:path.resolve('crates/render/resources/classroom/layout.js')});
   return page.evaluate(()=>{const s=document.querySelector('.slide');MathBankLayout.position(s,true);const result=MathBankLayout.inspect(s);return {result,top:[...s.querySelectorAll('.figure-group')].map(g=>parseFloat(g.style.top)),widths:[...s.querySelectorAll('.figure-group')].map(g=>g.offsetWidth)};});
  };
  const short=await render(2,3);assert(short.result.passed);assert.deepEqual(short.top,[285,285]);
  const long=await render(4,38);assert(long.result.passed);assert(long.top[0]>285);assert(long.top.every(y=>Math.abs(y-long.top[0])<.01));assert.deepEqual(long.widths,[240,240,240,240]);
  const renamed=await page.evaluate(()=>{const s=document.querySelector('.slide');s.id='unrelated';s.dataset.questionId='changed';s.querySelectorAll('.figure-group').forEach((g,i)=>g.dataset.figureId='new-'+i);MathBankLayout.position(s,true);return [...s.querySelectorAll('.figure-group')].map(g=>parseFloat(g.style.top));});assert.deepEqual(renamed,long.top);
  const manual=await page.evaluate(()=>{const s=document.querySelector('.slide'),g=s.querySelector('.figure-group');g.style.top='560px';MathBankLayout.position(s,true);return g.style.top;});assert.equal(manual,'560px');
  const explicit=await page.evaluate(()=>{const s=document.querySelector('.slide'),g=s.querySelector('.figure-group');g.removeAttribute('data-auto-position');g.style.top='210px';MathBankLayout.position(s,true);return g.style.top;});assert.equal(explicit,'210px');
  const overflow=await render(4,80);assert(overflow.result.issues.some(i=>i.reason==='no_safe_automatic_position'));
  console.log('PASS: short/long stems, 2/4 options, identity independence, manual placements, overflow.');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
