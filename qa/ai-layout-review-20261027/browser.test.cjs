const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const root=__dirname;
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true}),errors=[];
 const fresh=async file=>{const context=await browser.newContext({viewport:{width:1366,height:768},acceptDownloads:true});const page=await context.newPage();page.on('pageerror',e=>errors.push(e.message));await page.goto(pathToFileURL(file).href);await page.waitForFunction(()=>!!window.courseware);return {context,page}};
 const go=async(page,id)=>{await page.evaluate(id=>courseware.goTo(id),id);return page.evaluate(()=>courseware.inspectLayout())};
 const positions=page=>page.locator('.slide.active .figure-group').evaluateAll(gs=>gs.map(g=>({left:g.style.left,top:g.style.top,width:g.style.width})));
 const drag=async(page,dx,dy)=>{const box=await page.locator('.slide.active .figure-group').boundingBox(),unit=await page.locator('.slide.active').evaluate(s=>s.getBoundingClientRect().width/1600);await page.mouse.move(box.x+box.width/2,box.y+box.height/2);await page.mouse.down();await page.mouse.move(box.x+box.width/2+dx*unit,box.y+box.height/2+dy*unit,{steps:4});await page.mouse.up()};
 try{
  const dir=path.join(root,'published-preview'),file=path.join(dir,fs.readdirSync(dir).find(n=>n.endsWith('.html')));
  const {context,page}=await fresh(file),ids=await page.evaluate(()=>Object.keys(courseware.data.pages)),checked=[];
  for(const [index,id] of ids.entries()){
   const report=await go(page,id);assert.ok(report.passed,id+': '+JSON.stringify(report.issues));
   for(const f of report.figures)assert.ok(Math.abs(f.image.bottom-f.image.top-320)<.8);
   const screenshot=`frame-${index}.png`;await page.screenshot({path:path.join(root,screenshot)});checked.push({page:id,screenshot});
  }
  await go(page,'free-main');await drag(page,-16,8);const ordinary=await positions(page);await page.setViewportSize({width:1600,height:900});await page.evaluate(()=>courseware.inspectLayout());assert.deepEqual(await positions(page),ordinary);
  await page.locator('#penToggle').click();const slide=await page.locator('.slide.active').boundingBox(),unit=slide.width/1600;await page.mouse.move(slide.x+150*unit,slide.y+690*unit);await page.mouse.down();await page.mouse.move(slide.x+260*unit,slide.y+705*unit,{steps:5});await page.mouse.up();await page.locator('#gestureBtn').click();
  await go(page,'crowded-continuation');const base=await positions(page);assert.deepEqual(base,[{left:'1120px',top:'390px',width:'340px'}]);await drag(page,-20,-15);const moved=await positions(page);assert.notDeepEqual(moved,base);
  const downloading=page.waitForEvent('download');await page.locator('#exportBtn').click();const download=await downloading,saved=path.join(root,'saved-reopened.html');await download.saveAs(saved);await context.close();
  const reopened=await fresh(saved);await go(reopened.page,'free-main');assert.deepEqual(await positions(reopened.page),ordinary);const ink=await reopened.page.evaluate(()=>JSON.parse(document.getElementById('portable-state').textContent).ink['free-main']);assert.ok(ink.length===1&&ink[0].points.length>=2);
  await go(reopened.page,'crowded-continuation');assert.deepEqual(await positions(reopened.page),moved);await reopened.page.locator('#resetImagesBtn').click();assert.deepEqual(await positions(reopened.page),base);await go(reopened.page,'free-main');assert.deepEqual(await positions(reopened.page),ordinary);await reopened.context.close();
  assert.deepEqual(errors,[]);fs.writeFileSync(path.join(root,'browser-result.json'),JSON.stringify({pages:checked,height_320:true,manual_position_survives_resize:true,saved_positions_and_ink:true,reset_restores_confirmed_layout:true,other_page_edits_preserved:true,page_errors:errors},null,2));
  console.log('PASS all five pages, 320px, saved positions and ink, reopen and reset');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
