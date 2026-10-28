const fs=require('node:fs');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true});
 const page=await browser.newPage({viewport:{width:1366,height:900}}),errors=[];
 page.on('pageerror',e=>errors.push(e.message));
 await page.goto(pathToFileURL(__dirname+'/第9周题图审核.html').href);
 const data=await page.locator('#review-data').evaluate(e=>JSON.parse(e.textContent));
 if(data.figures.length!==18)throw Error('Expected 18 figure pairs');
 const labels=[];
 for(let i=0;i<18;i++){
  const images=await page.locator('.compare img').evaluateAll(async ims=>{await Promise.all(ims.map(im=>im.decode()));return ims.map(im=>({loaded:im.complete&&im.naturalWidth>0,embedded:im.src.startsWith('data:')}))});
  if(images.length!==2||images.some(im=>!im.loaded||!im.embedded))throw Error('Missing figure pair '+i);
  labels.push(await page.locator('h2').innerText());
  if(i===0){await page.locator('[data-side="candidate"]').click();if(!await page.locator('#zoom').isVisible())throw Error('Zoom failed');await page.locator('#close').click();}
  if(i<17)await page.locator('#next').click();
 }
 await page.locator('#prev').click();await page.locator('#next').click();
 await page.screenshot({path:__dirname+'/review-screen.png',fullPage:true});
 if(errors.length)throw Error(errors.join('\n'));
 fs.writeFileSync(__dirname+'/review-check.json',JSON.stringify({figures:18,pairs_loaded:18,embedded:true,zoom:true,navigation:true,script_errors:errors,approval_actions_performed:false,labels},null,2));
 await browser.close();console.log('PASS: 18 embedded figure pairs, zoom, navigation; no approval actions performed.');
})().catch(e=>{console.error(e);process.exitCode=1;});
