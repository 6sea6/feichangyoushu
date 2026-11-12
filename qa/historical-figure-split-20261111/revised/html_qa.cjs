const fs=require('fs'),path=require('path'),{pathToFileURL}=require('url');
const {chromium}=require(process.argv[2]);
const root=path.resolve(process.argv[5]||__dirname),input=path.resolve(process.argv[4]||path.join(__dirname,'课堂预览-待审批.html'));
fs.mkdirSync(root,{recursive:true});
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.argv[3]});
 const context=await browser.newContext({viewport:{width:1366,height:768},acceptDownloads:true});
 const page=await context.newPage(),errors=[],results=[];
 page.on('pageerror',e=>errors.push(e.message));
 await page.goto(pathToFileURL(input).href,{timeout:120000});
 await page.waitForFunction(()=>!!window.courseware);await page.evaluate(()=>document.fonts.ready);
 const all=await page.evaluate(()=>Object.entries(courseware.data.pages).map(([id,m])=>({id,kind:m.kind})));
 fs.mkdirSync(path.join(root,'screenshots'),{recursive:true});
 for(const viewport of [{width:1280,height:720},{width:1366,height:768},{width:1920,height:1080}]){
  await page.setViewportSize(viewport);
  for(const item of all){
   await page.evaluate(id=>courseware.goTo(id),item.id);
   const geometry=await page.evaluate(async()=>{const diagnostic=await courseware.inspectLayout();const s=document.querySelector('.slide.active'),r=s.getBoundingClientRect(),scale=r.width/1600;const box=e=>{const b=e.getBoundingClientRect();return {x:(b.x-r.x)/scale,y:(b.y-r.y)/scale,w:b.width/scale,h:b.height/scale}};
    return {diagnostic,figures:[...s.querySelectorAll('.figure-group')].map(g=>({id:g.dataset.figureId,box:box(g),valid:g.querySelector('img')?.naturalWidth>0})),text:s.querySelector('.qtext')?box(s.querySelector('.qtext')):null,bodyFont:s.querySelector('.qtext')?getComputedStyle(s.querySelector('.qtext')).fontSize:null};});
   results.push({...item,viewport,...geometry});
   if(viewport.width===1366)await page.screenshot({path:path.join(root,'screenshots',`${String(all.indexOf(item)).padStart(2,'0')}-${item.id.replace(/[^a-zA-Z0-9_-]/g,'_')}.png`)});
  }
 }
 // Real independent figure interactions, including a saved offline reopen.
 await page.setViewportSize({width:1366,height:768});
 const choice=all.find(x=>x.id.includes('s3-q1-')||x.id.includes('s3-p1-im1'))||all.find(x=>x.kind==='question');
 await page.evaluate(id=>courseware.goTo(id),choice.id);await page.evaluate(()=>courseware.inspectLayout());
 let figure=page.locator('.slide.active .figure-group').first();await figure.click();
 const start=await figure.boundingBox();
 await page.mouse.move(start.x+start.width/2,start.y+start.height/2);await page.mouse.down();await page.mouse.move(start.x+start.width/2-35,start.y+start.height/2+20,{steps:6});await page.mouse.up();
 const moved=await figure.getAttribute('style');await figure.hover();await page.mouse.wheel(0,-100);await page.waitForTimeout(100);
 const scaled=await figure.getAttribute('style');
 await page.locator('#penToggle').click();await page.mouse.move(700,180);await page.mouse.down();await page.mouse.move(760,210,{steps:8});await page.mouse.up();
 const downloadPromise=page.waitForEvent('download');await page.locator('#exportBtn').click();const download=await downloadPromise;const saved=path.join(root,'保存重开验收.html');await download.saveAs(saved);
 const fresh=await browser.newContext({viewport:{width:1366,height:768}});const reopened=await fresh.newPage();await reopened.goto(pathToFileURL(saved).href+'#page='+encodeURIComponent(choice.id),{timeout:120000});await reopened.waitForFunction(()=>!!window.courseware);await reopened.evaluate(()=>courseware.inspectLayout());
 const restored=await reopened.locator('.slide.active .figure-group').first().getAttribute('style');
 const portable=await reopened.evaluate(()=>JSON.parse(document.getElementById('portable-state').textContent));
 await reopened.locator('#resetImagesBtn').click();const reset=await reopened.locator('.slide.active .figure-group').first().getAttribute('style');
 const interactions={page:choice.id,moved,scaled,restored,reset,saved_position:restored===scaled,ink_strokes:(portable.ink[choice.id]||[]).length};
 await fresh.close();
 const review=await context.newPage();await review.goto(pathToFileURL(path.join(__dirname,'历史题图裁分审核.html')).href,{timeout:120000});
 await review.evaluate(()=>Promise.all([...document.images].map(i=>i.decode().catch(()=>{}))));
 const reviewResult=await review.evaluate(()=>({images:JSON.parse(document.getElementById('review-data').textContent).figures.length,title:document.title,broken:[...document.querySelectorAll('img[src]')].filter(i=>!i.complete||!i.naturalWidth).length}));
 await review.screenshot({path:path.join(root,'审核页.png')});
 const report={pages:all.length,errors,results,interactions,review:reviewResult};fs.writeFileSync(path.join(root,'html-qa.json'),JSON.stringify(report,null,2));
 console.log(JSON.stringify({pages:all.length,errors,interactions,review:reviewResult,diagnostics:results.filter(r=>!r.diagnostic.passed).map(r=>({id:r.id,viewport:r.viewport,issues:r.diagnostic.issues}))}));await browser.close();
})().catch(e=>{console.error(e);process.exit(1)});
