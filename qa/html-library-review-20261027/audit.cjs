const fs=require('node:fs'),path=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const root=__dirname,stage=process.argv[2]||'before';
(async()=>{
 const dir=path.join(root,stage),result=JSON.parse(fs.readFileSync(path.join(dir,'preview-result.json'),'utf8'));
 const browser=await chromium.launch({channel:'msedge',headless:true});
 const errors=[],records=[];fs.mkdirSync(path.join(dir,'screens'),{recursive:true});
 try{
  const page=await browser.newPage({viewport:{width:1280,height:720}});
  page.on('pageerror',e=>errors.push(e.message));
  await page.goto(pathToFileURL(result.exports.html.saved_path).href,{timeout:120000});
  await page.waitForFunction(()=>!!window.courseware,{timeout:120000});
  const pages=await page.evaluate(()=>Object.entries(courseware.data.pages).map(([id,p])=>({id,...p})));
  fs.writeFileSync(path.join(dir,'pages.json'),JSON.stringify(pages,null,2));
  for(const [index,p] of pages.entries()){
   await page.evaluate(id=>courseware.goTo(id,false),p.id);
   const layout=await page.evaluate(async()=>{await document.fonts.ready;await Promise.all([...document.querySelectorAll('.slide.active img')].map(i=>i.decode().catch(()=>{})));return await courseware.inspectLayout()});
   const extra=await page.evaluate(()=>{const s=document.querySelector('.slide.active'),r=s.getBoundingClientRect(),u=r.width/1600;return {figures:[...s.querySelectorAll('.figure-group')].map(g=>({id:g.dataset.figureId,style:g.getAttribute('style'),auto:g.dataset.autoPosition,revision:g.dataset.layoutRevision,image:[...g.querySelectorAll('img')].map(i=>({nw:i.naturalWidth,nh:i.naturalHeight,width:i.getBoundingClientRect().width/u,height:i.getBoundingClientRect().height/u}))})),text:s.querySelector('.qtext')?.innerText,scrollOverflow:[...s.querySelectorAll('.column,.dir-columns,.directory-body,.qtext')].filter(e=>e.scrollHeight>e.clientHeight+2&&getComputedStyle(e).overflowY==='hidden').map(e=>e.className)}});
   records.push({index,id:p.id,kind:p.kind,...layout,...extra});
   await page.screenshot({path:path.join(dir,'screens',String(index).padStart(4,'0')+'.jpg'),type:'jpeg',quality:78});
   if(index%50===0){fs.writeFileSync(path.join(dir,'audit.json'),JSON.stringify({errors,records}));console.log(stage,index,'/',pages.length,'issues',records.filter(r=>!r.passed).length)}
  }
  fs.writeFileSync(path.join(dir,'audit.json'),JSON.stringify({errors,records},null,2));
  console.log('DONE',stage,records.length,'issues',records.filter(r=>!r.passed).length,errors);
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
