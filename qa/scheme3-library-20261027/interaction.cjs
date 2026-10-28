const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const root=__dirname,file=JSON.parse(fs.readFileSync(path.join(root,'final/preview-result.json'))).exports.html.saved_path;
 const repairs=JSON.parse(fs.readFileSync(path.join(root,'layouts.json'))),sample=repairs.find(r=>r.split&&r.placements.length===1);
 const browser=await chromium.launch({channel:'msedge',headless:true});
 const state=p=>p.evaluate(()=>[...document.querySelectorAll('.slide.active .figure-group')].map(g=>({id:g.dataset.figureId,left:g.style.left,top:g.style.top,width:g.style.width})));
 try{
  const c=await browser.newContext({viewport:{width:1280,height:720},acceptDownloads:true,offline:true}),p=await c.newPage();
  await p.goto(pathToFileURL(file).href,{timeout:120000});await p.waitForFunction(()=>!!window.courseware);
  await p.evaluate(id=>courseware.goTo(id),sample.id);await p.evaluate(()=>courseware.inspectLayout());
  const original=await state(p),fig=p.locator('.slide.active .figure-group').first(),box=await fig.boundingBox();
  await p.mouse.move(box.x+box.width/2,box.y+box.height/2);await p.mouse.down();await p.mouse.move(box.x+box.width/2+14,box.y+box.height/2+10,{steps:5});await p.mouse.up();
  await p.mouse.wheel(0,-60);await p.waitForTimeout(100);
  const edited=await state(p);assert.notDeepEqual(edited,original,'Drag/zoom should change layout');
  await p.locator('#penToggle').click();const board=await p.locator('#board').boundingBox();
  await p.mouse.move(board.x+100,board.y+80);await p.mouse.down();await p.mouse.move(board.x+150,board.y+100,{steps:8});await p.mouse.up();
  const ink=await p.evaluate(()=>JSON.parse(localStorage.getItem('touch-math:'+courseware.data.id+':ink:'+courseware.current)));assert(ink.length>0);
  const downloadPromise=p.waitForEvent('download',{timeout:120000});await p.locator('#exportBtn').click();const download=await downloadPromise;
  const saved=path.join(root,'final/saved-reopened.html');await download.saveAs(saved);await c.close();
  const fresh=await browser.newContext({viewport:{width:1280,height:720},offline:true}),q=await fresh.newPage();
  await q.goto(pathToFileURL(saved).href,{timeout:120000});await q.waitForFunction(()=>!!window.courseware);await q.evaluate(id=>courseware.goTo(id),sample.id);await q.evaluate(()=>courseware.inspectLayout());
  assert.deepEqual(await state(q),edited,'Saved HTML should preserve edited positions offline');
  const portableInk=await q.evaluate(()=>JSON.parse(document.getElementById('portable-state').textContent).ink[courseware.current]);assert.deepEqual(portableInk,ink);
  await q.locator('#resetImagesBtn').click();assert.deepEqual(await state(q),original,'Reset must restore newly reviewed sizes and positions');
  assert((await q.evaluate(()=>courseware.inspectLayout())).passed);
  await q.screenshot({path:path.join(root,'final/reset-proof.jpg'),type:'jpeg',quality:90});
  fs.writeFileSync(path.join(root,'final/interaction-proof.json'),JSON.stringify({offline:true,drag_zoom:true,ink_saved:true,save_reopen_layout_preserved:true,reset_to_reviewed_layout:true,page:sample.id},null,2));
  await fresh.close();console.log('Offline drag / zoom / ink / save / reopen / reset PASS');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
