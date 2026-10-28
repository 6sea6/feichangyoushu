const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const root=__dirname,layouts=JSON.parse(fs.readFileSync(path.join(root,'layouts.json'))),browser=await chromium.launch({channel:'msedge',headless:true}),onlyOne=process.argv.includes('--style-1'),records=onlyOne?JSON.parse(fs.readFileSync(path.join(root,'verification.json'))).records.filter(r=>r.style!==1):[],errors=[];
 try{for(const style of onlyOne?[1]:[1,2,3]){
  const file=JSON.parse(fs.readFileSync(path.join(root,`style-${style}/preview-result.json`))).exports.html.saved_path;
  for(const viewport of [{width:1280,height:720},{width:1366,height:768},{width:1920,height:1080}]){
   const c=await browser.newContext({viewport,offline:true,acceptDownloads:true}),p=await c.newPage();p.on('pageerror',e=>errors.push(e.message));
   await p.goto(pathToFileURL(file).href);await p.waitForFunction(()=>!!window.courseware);
   const ids=await p.evaluate(()=>Object.keys(courseware.data.pages));
   fs.mkdirSync(path.join(root,'screens',String(style)),{recursive:true});
   for(const id of ids){await p.evaluate(id=>courseware.goTo(id,false),id);const checked=await p.evaluate(()=>courseware.inspectLayout());records.push({style,viewport,...checked});assert(checked.passed,JSON.stringify(checked.issues));
    const intended=layouts[style].find(r=>r.id===id);
    if(intended){const geometry=await p.evaluate(()=>{const g=document.querySelector('.slide.active .figure-group');return {x:parseFloat(g.style.left),y:parseFloat(g.style.top),width:parseFloat(g.style.width)}});for(const k of ['x','y','width'])assert(Math.abs(geometry[k]-intended.placement[k])<.01,`Placement ${k} differs`);}
    if(viewport.width===1280)await p.screenshot({path:path.join(root,'screens',String(style),id+'.jpg'),type:'jpeg',quality:90});
   }
   if(viewport.width===1280){
    await p.evaluate(()=>courseware.goTo('q1-p1',false));const g=p.locator('.slide.active .figure-group').first(),before=await g.getAttribute('style');await g.click();await p.mouse.wheel(0,-80);await p.waitForTimeout(60);await p.locator('#resetImagesBtn').click();
    const pl=await g.evaluate(g=>({x:parseFloat(g.style.left),y:parseFloat(g.style.top),width:parseFloat(g.style.width)})),expected=layouts[style].find(r=>r.id==='q1-p1').placement;for(const k of ['x','y','width'])assert(Math.abs(pl[k]-expected[k])<.01);
   }
   await c.close();
  }
 }}finally{await browser.close()}
 assert.deepEqual(errors,[]);fs.writeFileSync(path.join(root,'verification.json'),JSON.stringify({errors,records,reset_all_styles:true},null,2));console.log('PASS',records.length,'page/viewport checks; reset restores each style');
})().catch(e=>{console.error(e);process.exitCode=1});
