const fs=require('node:fs');const path=require('node:path');
const{chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const folder=process.argv[2]||'synthetic';
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{for(const name of ['spacing','scaled']){
  const page=await browser.newPage();await page.route('**/*',route=>route.abort());
  await page.setContent(fs.readFileSync(path.join(__dirname,folder,name+'.html'),'utf8'));
  await page.waitForFunction(()=>window.__MATH_BANK_PRINT_READY__||window.__MATH_BANK_PRINT_ERROR__);
  const error=await page.evaluate(()=>window.__MATH_BANK_PRINT_ERROR__);if(error)throw Error(error);
  await page.pdf({path:path.join(__dirname,folder,name+'.pdf'),preferCSSPageSize:true,printBackground:true});
  await page.close();
 }}finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
