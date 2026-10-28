const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const root=__dirname,dir=path.join(root,'final'),repairs=JSON.parse(fs.readFileSync(path.join(root,'all-repairs.json'),'utf8'));
 const file=JSON.parse(fs.readFileSync(path.join(dir,'preview-result.json'),'utf8')).exports.html.saved_path;
 const browser=await chromium.launch({channel:'msedge',headless:true}),records=[],errors=[];
 fs.mkdirSync(path.join(dir,'screens'),{recursive:true});
 try{
  for(const viewport of [{width:1280,height:720},{width:1366,height:768},{width:1920,height:1080}]){
   const context=await browser.newContext({viewport,acceptDownloads:true}),page=await context.newPage();
   page.on('pageerror',e=>errors.push(e.message));
   await page.goto(pathToFileURL(file).href,{timeout:120000});await page.waitForFunction(()=>!!window.courseware);
   const pages=await page.evaluate(()=>Object.entries(courseware.data.pages).map(([id,p])=>({id,...p})));
   for(const [index,p] of pages.entries()){
    await page.evaluate(id=>courseware.goTo(id,false),p.id);
    const inspected=await page.evaluate(async()=>{const r=await courseware.inspectLayout(),slide=document.querySelector('.slide.active'),geo=MathBankLayout.geometry(slide),bounds=geo.rect(slide),extra=[];
     for(const el of slide.querySelectorAll('.column,.dir-head,.slide-head,[data-jump]')){const b=geo.rect(el);if(b.left<-.75||b.right>1600.75||b.top<0||b.bottom>900.75)extra.push({reason:'directory_or_heading_outside',class:el.className});}
     return {...r,passed:r.passed&&!extra.length,issues:[...r.issues,...extra]};
    });
    records.push({viewport,index,...inspected});
    if((viewport.width===1280&&repairs.some(r=>r.id===p.id))||!inspected.passed)await page.screenshot({path:path.join(dir,'screens',`${viewport.width}-${index}.jpg`),type:'jpeg',quality:85});
    if(index%300===0){console.log(viewport.width,index,'/',pages.length,'failures',records.filter(r=>!r.passed).length);fs.writeFileSync(path.join(dir,'verification.json'),JSON.stringify({errors,records}));}
   }
   await context.close();
  }
  fs.writeFileSync(path.join(dir,'verification.json'),JSON.stringify({errors,records},null,2));
  assert.equal(records.filter(r=>!r.passed).length,0,'Layout failures');assert.deepEqual(errors,[]);
  console.log('PASS',records.length,'page/viewport combinations; no script errors');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
