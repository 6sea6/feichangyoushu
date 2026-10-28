const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true});
 const page=await browser.newPage({viewport:{width:1366,height:768}});
 const errors=[];page.on('pageerror',e=>errors.push(e.message));
 await page.goto('file:///D:/实验/1/qa/week9-package-20261026/preflight/preview/预检课时.html');
 await page.screenshot({path:__dirname+'/html.png'});
 console.log(JSON.stringify({title:await page.title(),errors}));await browser.close();
})();
