// Run against a normal HTML export, using the shared runtime without ID-specific branches.
const {chromium}=require('playwright'),assert=require('assert/strict'),fs=require('fs'),path=require('path'),os=require('os'),{pathToFileURL}=require('url');
(async()=>{const browser=await chromium.launch({channel:'msedge',headless:true});try{
 const context=await browser.newContext({viewport:{width:1366,height:768},acceptDownloads:true});await context.setOffline(true);
 const p=await context.newPage(),errors=[];p.on('pageerror',e=>errors.push(e.message));
 await p.goto(pathToFileURL(path.resolve(process.argv[2])).href);await p.waitForFunction(()=>window.courseware);
 const id=await p.evaluate(()=>Object.keys(courseware.data.pages).find(id=>JSON.parse(document.getElementById('packed-page-'+id).textContent).includes('data-auto-min-scale="0.85"')));
 await p.evaluate(id=>courseware.goTo(id),id);await p.evaluate(()=>document.fonts.ready);
 const originalId=await p.locator('.slide.active .figure-group').first().getAttribute('data-figure-id');
 async function sample(mode,identity='arbitrary'){
 return p.evaluate(({id,mode,identity})=>{
  const s=document.querySelector('.slide.active'),g=s.querySelector('.figure-group'),text=s.querySelector('.qtext'),origin=s.getBoundingClientRect(),unit=origin.width/1600;
  g.dataset.figureId=identity;g.style.width=g.dataset.autoWidth+'px';g.style.left=g.dataset.autoLeft+'px';delete g.dataset.autoPositioned;
  g.dataset.autoMinLeft=g.dataset.autoLeft;
  g.dataset.autoMinScale=mode==='ordinary'?'1':'0.85';text.innerHTML='';
  if(mode!=='short'){
   const group=g.getBoundingClientRect(),gap=18;
   const controls=[...document.querySelectorAll('#toolbar,#pageCounter,.slide.active .back-link')].filter(n=>!n.hidden).map(n=>n.getBoundingClientRect()).filter(r=>group.left<r.right+gap*unit&&group.right>r.left-gap*unit);
   const bottom=Math.min(882,...controls.map(r=>(r.top-origin.top)/unit-gap));
   const wanted=mode==='severe'?bottom-200:bottom-(g.offsetHeight-20)*.94-20-gap;
   const span=document.createElement('span');span.textContent='需要避让的正文'.repeat(5);span.style.cssText='position:absolute;left:0;top:0;white-space:nowrap';text.appendChild(span);
   const range=document.createRange();range.selectNodeContents(span);span.style.top=(wanted-(range.getBoundingClientRect().bottom-origin.top)/unit)+'px';
  }
  courseware.goTo(id);
  return {scale:Number(g.dataset.autoScale),overflow:g.dataset.layoutOverflow,width:parseFloat(g.style.width),left:parseFloat(g.style.left),top:parseFloat(g.style.top)};
 },{id,mode,identity});
 }
 assert.equal((await sample('short')).scale,1);
 const mild=await sample('mild');assert(mild.scale>=.85&&mild.scale<1&&mild.overflow==='0',JSON.stringify(mild));
 const renamed=await sample('mild','different');assert.deepEqual(renamed,mild);
 const severe=await sample('severe');assert.equal(severe.scale,.85);assert.equal(severe.overflow,'1');
 const ordinary=await sample('ordinary');assert.equal(ordinary.scale,1);assert.equal(ordinary.overflow,'1');
 await sample('short');
 await p.setViewportSize({width:1280,height:720});await p.setViewportSize({width:1920,height:1080});
 assert.equal(await p.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.left)),Number(await p.locator('.slide.active .figure-group').getAttribute('data-auto-left')));
 const base=await sample('mild',originalId);await p.locator('.slide.active .figure-group').evaluate(g=>g.style.top='455px');
 await p.setViewportSize({width:1366,height:768});await p.evaluate(id=>courseware.goTo(id),id);
 assert.equal(await p.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.top)),455);
 const temporary=fs.mkdtempSync(path.join(os.tmpdir(),'composite-fit-'));
 try{
  const pending=p.waitForEvent('download');await p.locator('#exportBtn').click();const download=await pending,file=path.join(temporary,'saved.html');await download.saveAs(file);
  const second=await browser.newContext({viewport:{width:1366,height:768}});await second.setOffline(true);const reopened=await second.newPage();
  await reopened.goto(pathToFileURL(file).href);await reopened.waitForFunction(()=>window.courseware);await reopened.evaluate(id=>courseware.goTo(id),id);
  assert.equal(await reopened.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.top)),455);
  await reopened.locator('#resetImagesBtn').click();
  assert.equal(await reopened.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.top)),base.top);
  await second.close();
 }finally{fs.rmSync(temporary,{recursive:true,force:true});}
 const dense=async(identity,count=3)=>p.evaluate(({identity,count})=>{
  const slide=document.querySelector('.slide.active'),text=slide.querySelector('.qtext'),g=slide.querySelector('.figure-group');
  text.replaceChildren(...[36,...Array(count).fill(49)].map(length=>{
   const paragraph=document.createElement('p');
   paragraph.textContent='数学'.repeat(Math.ceil(length/2)).slice(0,length);
   return paragraph;
  }));
  Object.assign(g.dataset,{figureId:identity,autoWidth:'700',autoLeft:'730',autoMinLeft:'86',autoTop:'340',autoMinScale:'0.85'});
  g.querySelector('img').style.aspectRatio='1.9';
  delete g.dataset.autoPositioned;
  delete g.dataset.autoCompactText;
  MathBankLayout.position(slide,true);
  return {compact:slide.classList.contains('auto-compact-figure-text'),size:getComputedStyle(text).fontSize,
   scale:Number(g.dataset.autoScale),report:MathBankLayout.inspect(slide).issues.map(issue=>issue.reason)};
 },{identity,count});
 const fitted=await dense('dense');
 assert(fitted.compact&&fitted.size==='35px'&&fitted.scale>=.85&&fitted.report.length===0,JSON.stringify(fitted));
 assert.deepEqual(await dense('renamed-dense'),fitted);
 const unfitted=await dense('too-long',5);
 assert(!unfitted.compact&&unfitted.report.includes('no_safe_automatic_position'),JSON.stringify(unfitted));
 assert.deepEqual(errors,[]);console.log('PASS composite: regular fit, paragraph fallback, lower bound/reject, renamed identity, resize, saved move and reset.');
 }finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1});
