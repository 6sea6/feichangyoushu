const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const file=JSON.parse(fs.readFileSync(process.argv[2]||path.join(__dirname,'result.json'),'utf8').replace(/^\uFEFF/,'')).exports.html.saved_path;
 const browser=await chromium.launch({channel:'msedge',headless:true});const errors=[],checks=[];
 try{
  const context=await browser.newContext({viewport:{width:1600,height:900},offline:true});const page=await context.newPage();page.on('pageerror',e=>errors.push(e.message));
  await page.goto(pathToFileURL(file).href);await page.waitForFunction(()=>!!window.courseware);
  for(const id of ['test3-q10-p1','test1-q23-p1']){
   await page.evaluate(id=>courseware.goTo(id,false),id);
   const inspected=await page.evaluate(async()=>{
    await document.fonts.ready;
    const slide=document.querySelector('.slide.active');await Promise.all([...slide.querySelectorAll('img')].map(i=>i.decode().catch(()=>{})));
    return {layout:await courseware.inspectLayout(),paragraphs:[...slide.querySelectorAll('.stem p')].map(p=>p.innerText)};
   });
   checks.push({id,...inspected});await page.screenshot({path:path.join(__dirname,id+'.png')});
  }
  await page.evaluate(()=>courseware.goTo('test3-q10-p1',false));
  const legacy=await page.evaluate(()=>[...document.querySelectorAll('.slide.active .figure-group')].map(g=>{
   const c=g.cloneNode(true);for(const a of [...c.attributes])if(a.name.startsWith('data-auto-')||a.name==='data-layout-revision'||a.name==='data-layout-overflow')c.removeAttribute(a.name);
   c.dataset.baseTop='285px';c.style.top='285px';return c.outerHTML;
  }));
  const restoreLegacy=async manual=>{
   await page.evaluate(({records,manual})=>{
    if(manual){const t=document.createElement('template');t.innerHTML=records[0];t.content.firstElementChild.style.top='500px';records[0]=t.innerHTML;}
    courseware.goTo(courseware.data.root,false);
    localStorage.setItem('touch-math:'+courseware.data.id+':figures:test3-q10-p1',JSON.stringify(records));
   },{records:[...legacy],manual});
   await page.reload();await page.waitForFunction(()=>!!window.courseware);await page.evaluate(()=>courseware.goTo('test3-q10-p1',false));
   return page.evaluate(async()=>{const result=await courseware.inspectLayout();return {top:parseFloat(document.querySelector('.slide.active .figure-group').style.top),result};});
  };
  assert.equal((await restoreLegacy(true)).top,500,'A saved legacy user move must be preserved.');
  const automatic=await restoreLegacy(false);assert(automatic.top>285);assert(automatic.result.passed,'Untouched old defaults must adopt safe automatic positioning.');
 }finally{await browser.close();}
 fs.writeFileSync(path.join(__dirname,'html-review.json'),JSON.stringify({errors,checks},null,2));
 assert.deepEqual(errors,[]);assert(checks.every(c=>c.layout.passed));console.log('Two changed HTML pages render without layout errors.');
})().catch(e=>{console.error(e);process.exitCode=1});
