const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const root=__dirname;
(async()=>{
 const file=JSON.parse(fs.readFileSync(path.join(root,'synthetic-preview/preview-result.json'),'utf8')).exports.html.saved_path;
 assert.ok(!fs.readFileSync(file,'utf8').includes('本页题图空间不足'));
 const browser=await chromium.launch({channel:'msedge',headless:true});const errors=[];
 const fresh=async file=>{const context=await browser.newContext({viewport:{width:1366,height:768},acceptDownloads:true});const page=await context.newPage();page.on('pageerror',e=>errors.push(e.message));await page.goto(pathToFileURL(file).href);await page.waitForFunction(()=>!!window.courseware);return {context,page};};
 const go=async(page,id)=>{await page.evaluate(id=>courseware.goTo(id),id);await page.evaluate(()=>document.fonts.ready);for(const image of await page.locator('.slide.active img').all())await image.evaluate(i=>i.decode());return page.evaluate(()=>courseware.inspectLayout());};
 const positions=page=>page.locator('.slide.active .figure-group').evaluateAll(gs=>gs.map(g=>({left:g.style.left,top:g.style.top,width:g.style.width})));
 try{
  const {context,page}=await fresh(file);const pages=await page.evaluate(()=>Object.entries(courseware.data.pages).map(([id,p])=>({id,kind:p.kind})));let figures=0;
  for(const [n,p] of pages.entries()){
   const layout=await go(page,p.id);assert.ok(layout.passed,p.id+JSON.stringify(layout.issues));figures+=layout.figures.length;
   await page.screenshot({path:path.join(root,`synthetic-page-${n}.png`)});
  }
  assert.equal(pages.filter(p=>p.kind==='question').length,4);
  await go(page,'positioned-main');const base=await positions(page);assert.deepEqual(base,[{left:'1040px',top:'300px',width:'320px'}]);
  const box=await page.locator('.slide.active .figure-group').boundingBox();await page.mouse.move(box.x+box.width/2,box.y+box.height/2);await page.mouse.down();await page.mouse.move(box.x+box.width/2-15,box.y+box.height/2-10,{steps:4});await page.mouse.up();const moved=await positions(page);assert.notDeepEqual(moved,base);
  const pending=page.waitForEvent('download');await page.locator('#exportBtn').click();const downloaded=await pending;const saved=path.join(root,'synthetic-saved.html');await downloaded.saveAs(saved);await context.close();
  const reopened=await fresh(saved);await go(reopened.page,'positioned-main');assert.deepEqual(await positions(reopened.page),moved);await reopened.page.locator('#resetImagesBtn').click();assert.deepEqual(await positions(reopened.page),base);await reopened.context.close();
  assert.deepEqual(errors,[]);
  fs.writeFileSync(path.join(root,'browser-proof.json'),JSON.stringify({all_pages:pages,figures,authored_position_kept:true,saved_reopened_position:true,reset_baseline_preserved:true,errors},null,2));
  console.log('PASS all synthetic pages; authored move/save/reopen/reset');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
