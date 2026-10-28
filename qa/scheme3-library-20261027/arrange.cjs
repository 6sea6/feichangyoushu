const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const helper='C:/Users/MSI-NB/.codex/skills/create-math-data-package/scripts/html_scheme3_layout.js';
(async()=>{
 const root=__dirname,specs=JSON.parse(fs.readFileSync(path.join(root,'specs.json'))),sample=process.argv.includes('--samples'),retry=process.argv.includes('--retry')||process.argv.includes('--multi')||process.argv.includes('--semantic');
 const requested=sample?new Set(['q1-p1','q3-p1','q18-p1','q25-p1','q25-p2','g8exam01-q1-p1','ch17-l08-s4-q2-main','supp-ps-medium-q11-p1']):process.argv.includes('--semantic')?new Set(JSON.parse(fs.readFileSync(path.join(root,'semantic-review-ids.json')))):retry?new Set(JSON.parse(fs.readFileSync(path.join(root,'layouts.json'))).filter(r=>process.argv.includes('--multi')?r.placements.length>1:!r.passed).map(r=>r.id)):null;
 const out=sample?'samples':'draft',browser=await chromium.launch({channel:'msedge',headless:true}),page=await browser.newPage({viewport:{width:1280,height:720}});
 const rows=retry?JSON.parse(fs.readFileSync(path.join(root,'layouts.json'))).filter(r=>!requested.has(r.id)):[];
 try{
  await page.goto(pathToFileURL('D:/实验/wen/全部题库-HTML排版修订.html').href,{timeout:120000});await page.waitForFunction(()=>!!window.courseware);await page.addScriptTag({path:helper});
  const pages=await page.evaluate(()=>Object.keys(courseware.data.pages).filter(id=>courseware.data.pages[id].kind==='question'));
  fs.mkdirSync(path.join(root,out,'screens'),{recursive:true});
  for(const [index,id] of pages.entries()){
   if(requested&&!requested.has(id))continue;
   await page.evaluate(id=>courseware.goTo(id,false),id);await page.evaluate(()=>courseware.inspectLayout());
   if(!await page.locator('.slide.active .figure-group').count())continue;
   const row=await page.evaluate(specs=>MathBankMakerScheme3.arrange(document.querySelector('.slide.active'),{specs,revision:'scheme3-340-440-20261027-v1'}),specs);
   row.id=id;row.index=index;rows.push(row);await page.screenshot({path:path.join(root,out,'screens',id+'.jpg'),type:'jpeg',quality:86});
   if(sample&&row.passed){
    const invariant=await page.evaluate(async specs=>{const slide=document.querySelector('.slide.active'),copy=slide.cloneNode(true);copy.id='renamed-fixture';for(const g of copy.querySelectorAll('.figure-group')){specs['renamed-'+g.dataset.figureId]=specs[g.dataset.figureId];g.dataset.figureId='renamed-'+g.dataset.figureId;}slide.classList.remove('active');slide.after(copy);const r=await MathBankMakerScheme3.arrange(copy,{specs});copy.remove();slide.classList.add('active');return r;},specs);
    assert(invariant.passed,'Renamed fixture failed');assert.equal(invariant.split,row.split);for(let n=0;n<row.placements.length;n++)assert.deepEqual(invariant.placements[n].placement,row.placements[n].placement);
   }
   if(rows.length%50===0){console.log(rows.length,'pages, failures',rows.filter(r=>!r.passed).length);fs.writeFileSync(path.join(root,sample?'sample-layouts.json':'layouts.json'),JSON.stringify(rows));}
  }
 }finally{await browser.close()}
 fs.writeFileSync(path.join(root,sample?'sample-layouts.json':'layouts.json'),JSON.stringify(rows,null,2));
 console.log('DONE',rows.length,'pages',rows.reduce((n,r)=>n+r.placements.length,0),'figures; failures',rows.filter(r=>!r.passed).map(r=>({page:r.page,issues:r.checked.issues.map(i=>i.reason)})));
})().catch(e=>{console.error(e);process.exitCode=1});
