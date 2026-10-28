const fs=require('node:fs');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const assert=require('node:assert/strict');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const root=__dirname;
const html=dir=>path.join(root,dir,fs.readdirSync(path.join(root,dir)).find(n=>n.endsWith('.html')));
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true});
 const errors=[];
 const fresh=async(file)=>{const context=await browser.newContext({viewport:{width:1600,height:900},acceptDownloads:true});const page=await context.newPage();page.on('pageerror',e=>errors.push(e.message));await page.goto(pathToFileURL(file).href);await page.waitForFunction(()=>!!window.courseware);return {context,page}};
 const check=page=>page.evaluate(()=>courseware.inspectLayout());
 const go=async(page,id)=>{await page.evaluate(id=>courseware.goTo(id),id);return check(page)};
 const positions=page=>page.locator('.slide.active .figure-group').evaluateAll(gs=>gs.map(g=>({left:g.style.left,top:g.style.top,width:g.style.width})));
 const drag=async(page,dx,dy)=>{const figure=page.locator('.slide.active .figure-group');const box=await figure.boundingBox();const unit=await page.locator('.slide.active').evaluate(s=>s.getBoundingClientRect().width/1600);await page.mouse.move(box.x+box.width/2,box.y+box.height/2);await page.mouse.down();await page.mouse.move(box.x+box.width/2+dx*unit,box.y+box.height/2+dy*unit,{steps:4});await page.mouse.up();};
 try{
  const pond=await fresh(html('feedback-check'));
  const pondId=await pond.page.evaluate(()=>Object.keys(courseware.data.pages).find(id=>courseware.data.pages[id].kind==='question'));
  const report=await go(pond.page,pondId);assert.ok(report.passed);assert.ok(report.figures[0].left>1100);assert.ok(Math.abs(report.figures[0].image.bottom-report.figures[0].image.top-320)<.8);
  await pond.page.screenshot({path:path.join(root,'feedback-pond-verified.png')});await pond.context.close();
  const {context,page}=await fresh(html('published-preview'));
  const ids=await page.evaluate(()=>Object.keys(courseware.data.pages).filter(id=>courseware.data.pages[id].kind==='question'));
  const ordinary=ids.find(id=>id==='free-main'),special=ids.find(id=>id==='crowded-continuation');assert.ok(ordinary&&special);
  assert.ok((await go(page,ordinary)).passed);await drag(page,-16,8);const ordinaryMoved=await positions(page);await page.setViewportSize({width:1366,height:768});await check(page);assert.deepEqual(await positions(page),ordinaryMoved);
  await page.locator('#penToggle').click();const slide=await page.locator('.slide.active').boundingBox();const unit=slide.width/1600;await page.mouse.move(slide.x+150*unit,slide.y+690*unit);await page.mouse.down();await page.mouse.move(slide.x+260*unit,slide.y+705*unit,{steps:5});await page.mouse.up();await page.locator('#gestureBtn').click();
  assert.ok((await go(page,special)).passed);const specialBase=await positions(page);assert.deepEqual(specialBase,[{left:'1120px',top:'390px',width:'340px'}]);await page.screenshot({path:path.join(root,'reviewed-continuation-verified.png')});await drag(page,-20,-15);const specialMoved=await positions(page);assert.notDeepEqual(specialMoved,specialBase);
  const downloading=page.waitForEvent('download');await page.locator('#exportBtn').click();const download=await downloading;const saved=path.join(root,'saved-reopened.html');await download.saveAs(saved);await context.close();
  const reopened=await fresh(saved);await go(reopened.page,ordinary);assert.deepEqual(await positions(reopened.page),ordinaryMoved);const ink=await reopened.page.evaluate(id=>JSON.parse(document.getElementById('portable-state').textContent).ink[id],ordinary);assert.ok(ink.length===1&&ink[0].points.length>=2);
  await go(reopened.page,special);assert.deepEqual(await positions(reopened.page),specialMoved);await reopened.page.locator('#resetImagesBtn').click();assert.deepEqual(await positions(reopened.page),specialBase);await go(reopened.page,ordinary);assert.deepEqual(await positions(reopened.page),ordinaryMoved);await reopened.context.close();
  assert.deepEqual(errors,[]);
  fs.writeFileSync(path.join(root,'browser-result.json'),JSON.stringify({pond_320_safe_right:true,manual_position_survives_resize:true,saved_portable_positions:true,saved_ink:true,reset_restores_ai_layout:true,other_page_edits_preserved:true,page_errors:errors},null,2));
  console.log('PASS real pond layout; resize, saved positions and ink, AI reset and unrelated page edits');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
