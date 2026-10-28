const fs=require('node:fs');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const browser=await chromium.connectOverCDP('http://127.0.0.1:9349');
 const pages=browser.contexts().flatMap(c=>c.pages());
 const page=pages.find(p=>p.url().startsWith('http://127.0.0.1:5173/'));
 if(!page)throw Error('Trusted QA main page not found: '+pages.map(p=>p.url()).join(','));
 const input=JSON.parse(fs.readFileSync(process.argv[2],'utf8').replace(/^\ufeff/,''));
 const result=await page.evaluate(async input=>{
  if(input.poll)return window.__QA_RESULT__??{pending:true};
  if(input.expression)return eval(input.expression);
  const operation=window.__TAURI_INTERNALS__.invoke(input.command,input.args??{});
  if(input.start){window.__QA_RESULT__=null;operation.then(value=>window.__QA_RESULT__={ok:true,value}).catch(error=>window.__QA_RESULT__={ok:false,error});return {started:input.command};}
  return await operation;
 },input);
 if(process.argv[3])fs.writeFileSync(process.argv[3],JSON.stringify(result,null,2));
 console.log(JSON.stringify(result));
 process.exit(0);
})().catch(e=>{console.error(e);process.exit(1)});
