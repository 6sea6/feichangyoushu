const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
function packed(file){const text=fs.readFileSync(file,'utf8');return new Map([...text.matchAll(/<script type="application\/json" id="packed-page-([^"]+)">([\s\S]*?)<\/script>/g)].map(m=>[m[1],JSON.parse(m[2])]));}
(async()=>{
 const root=__dirname,dir=path.join(root,'final'),rows=JSON.parse(fs.readFileSync(path.join(root,'layouts.json'))),expected=new Map(rows.map(r=>[r.id,r]));
 const file=JSON.parse(fs.readFileSync(path.join(dir,'preview-result.json'))).exports.html.saved_path;
 const old=packed('D:/实验/wen/全部题库-HTML排版修订.html'),current=packed(file);let unchanged=0;
 for(const [id,markup]of old)if(!expected.has(id)){assert.equal(current.get(id),markup,'Unchanged page changed: '+id);unchanged++;}
 const browser=await chromium.launch({channel:'msedge',headless:true}),records=[],errors=[];fs.mkdirSync(path.join(dir,'screens'),{recursive:true});
 try{for(const viewport of [{width:1280,height:720},{width:1366,height:768},{width:1920,height:1080}]){
  const context=await browser.newContext({viewport,offline:true}),p=await context.newPage();p.on('pageerror',e=>errors.push(e.message));await p.goto(pathToFileURL(file).href,{timeout:120000});await p.waitForFunction(()=>!!window.courseware);
  const ids=await p.evaluate(()=>Object.keys(courseware.data.pages));
  for(const [index,id]of ids.entries()){
   await p.evaluate(id=>courseware.goTo(id,false),id);
   const inspected=await p.evaluate(async()=>{const r=await courseware.inspectLayout(),slide=document.querySelector('.slide.active'),geo=MathBankLayout.geometry(slide),issues=[];
    for(const el of slide.querySelectorAll('.column,.dir-head,.slide-head,[data-jump]')){const b=geo.rect(el);if(b.left<-.75||b.right>1600.75||b.top<0||b.bottom>900.75)issues.push({reason:'heading_or_directory_outside'});}
    const figures=[...slide.querySelectorAll('.figure-group')].map(g=>({id:g.dataset.figureId,placement:{x:parseFloat(g.style.left),y:parseFloat(g.style.top),width:parseFloat(g.style.width)}}));
    return {...r,passed:r.passed&&!issues.length,issues:[...r.issues,...issues],placements:figures};
   });
   if(expected.has(id)){const target=expected.get(id);for(const f of inspected.placements){const e=target.placements.find(t=>t.id===f.id);assert(e);for(const k of ['x','y','width'])assert(Math.abs(f.placement[k]-e.placement[k])<.02,'Saved placement differs: '+id);}}
   records.push({viewport,index,...inspected});
   if(viewport.width===1280&&(expected.has(id)||inspected.question===null)||!inspected.passed)await p.screenshot({path:path.join(dir,'screens',id+'.jpg'),type:'jpeg',quality:88});
   if(index%300===0){console.log(viewport.width,index,'/',ids.length,'failures',records.filter(r=>!r.passed).length);fs.writeFileSync(path.join(dir,'verification.json'),JSON.stringify({records,errors,unchangedPagesPreserved:unchanged}));}
  }
  await context.close();
 }}finally{await browser.close()}
 fs.writeFileSync(path.join(dir,'verification.json'),JSON.stringify({records,errors,unchangedPagesPreserved:unchanged},null,2));assert.deepEqual(errors,[]);assert.equal(records.filter(r=>!r.passed).length,0);
 console.log('PASS',records.length,'page/viewport checks;',unchanged,'unmodified packed pages preserved');
})().catch(e=>{console.error(e);process.exitCode=1});
