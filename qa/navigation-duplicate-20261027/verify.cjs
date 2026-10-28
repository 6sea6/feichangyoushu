const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const root=__dirname;
function read(file){const text=fs.readFileSync(file,'utf8'),records=new Map([...text.matchAll(/<script type="application\/json" id="packed-page-([^"]+)">([\s\S]*?)<\/script>/g)].map(m=>[m[1],JSON.parse(m[2])]));
 const data=JSON.parse(text.match(/<script[^>]*id="course-data"[^>]*>([\s\S]*?)<\/script>/)[1]);
 const main=text.match(/<main id="deck">([\s\S]*?)<canvas/)[1].replace('slide active ','slide ');records.set(data.root,main);
 return {data,records,assets:text.match(/<div id="packed-assets" hidden>([\s\S]*?)<\/div><\/body>/)[1]};}
(async()=>{
 const before=read(path.join(root,'../html-library-review-20261027/final/原资料选题.html'));
 const file=JSON.parse(fs.readFileSync(path.join(root,'export/preview-result.json'))).exports.html.saved_path,after=read(file);
 assert.equal(before.assets,after.assets,'Embedded image bytes must be preserved');
 const removed=[...before.records.keys()].filter(id=>!after.records.has(id)),changed=[...after.records.keys()].filter(id=>before.records.get(id)!==after.records.get(id));
 assert.equal(removed.length,1);assert.equal(before.data.pages[removed[0]].kind,'directory');
 const questionIds=Object.keys(before.data.pages).filter(id=>before.data.pages[id].kind==='question');
 for(const id of questionIds){assert.equal(before.records.get(id),after.records.get(id),'Question body and figure layout changed: '+id);assert.deepEqual(before.data.pages[id],after.data.pages[id]);}
 const browser=await chromium.launch({channel:'msedge',headless:true}),checks=[],errors=[];
 try{
  for(const viewport of [{width:1280,height:720},{width:1366,height:768},{width:1920,height:1080}]){
   const context=await browser.newContext({viewport,offline:true}),p=await context.newPage();p.on('pageerror',e=>errors.push(e.message));
   await p.goto(pathToFileURL(file).href,{timeout:120000});await p.waitForFunction(()=>!!window.courseware);
   for(const id of changed){await p.evaluate(id=>courseware.goTo(id,false),id);const result=await p.evaluate(async()=>{const r=await courseware.inspectLayout();return {...r,invalidTargets:[...document.querySelectorAll('.slide.active [data-jump]')].filter(b=>!courseware.data.pages[b.dataset.jump]).map(b=>b.dataset.jump)};});assert(result.passed);assert.deepEqual(result.invalidTargets,[]);checks.push({viewport,id,passed:true});}
   await p.evaluate(()=>courseware.goTo(courseware.data.root));await p.locator('.slide.active .card-title').filter({hasText:/^周末作业$/}).click();
   await p.evaluate(()=>courseware.inspectLayout());const names=await p.locator('.slide.active .card-title').allTextContents();assert.equal(names.length,8);assert(!names.includes('周末作业'));
   const weekly=await p.evaluate(()=>courseware.current);
   if(viewport.width===1280)await p.screenshot({path:path.join(root,'weekend-fixed.jpg'),type:'jpeg',quality:90});
   await p.locator('.slide.active .card').first().click();const lesson=await p.evaluate(()=>courseware.current);
   await p.locator('.slide.active .column .jump').first().click();assert.equal(await p.evaluate(()=>courseware.data.pages[courseware.current].kind),'question');
   await p.locator('#parentBtn').click();assert.equal(await p.evaluate(()=>courseware.current),lesson);
   await p.locator('#parentBtn').click();assert.equal(await p.evaluate(()=>courseware.current),weekly);
   await p.locator('#parentBtn').click();assert.equal(await p.evaluate(()=>courseware.current),after.data.root);
   await context.close();
  }
 }finally{await browser.close()}
 assert.deepEqual(errors,[]);const proof={removed,changed,questionPagesPreserved:questionIds.length,embeddedAssetsPreserved:true,checks,click_and_return_passed:true,errors};
 fs.writeFileSync(path.join(root,'verification.json'),JSON.stringify(proof,null,2));console.log('PASS',questionIds.length,'question pages unchanged;',checks.length,'directory/viewport checks; navigation and return pass');
})().catch(e=>{console.error(e);process.exitCode=1});
