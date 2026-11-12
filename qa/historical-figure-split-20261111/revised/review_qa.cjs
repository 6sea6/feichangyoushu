const fs=require('fs'),path=require('path'),{pathToFileURL}=require('url');
const {chromium}=require(process.argv[2]);
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.argv[3]});
 const page=await browser.newPage({viewport:{width:1366,height:768}});
 await page.goto(pathToFileURL(path.join(__dirname,'历史题图裁分审核.html')).href);
 const assets=await page.evaluate(async()=>{
  const figures=JSON.parse(document.getElementById('review-data').textContent).figures,failed=[];
  for(const f of figures)for(const side of ['original','candidate']){
   const image=new Image();image.src=f[side];try{await image.decode();}catch(e){failed.push({id:f.id,side});}
  }
  return {figures:figures.length,decoded_images:figures.length*2-failed.length,failed};
 });
 const first=await page.locator('#label').innerText();
 await page.locator('[data-side="candidate"]').click();
 const zoom=await page.locator('#zoom').evaluate(e=>e.open);await page.locator('#close').click();
 for(let i=1;i<assets.figures;i++)await page.locator('#next').click();
 const result={...assets,zoom,first,last:await page.locator('#label').innerText(),position:await page.locator('#position').innerText(),last_status:await page.locator('#badge').innerText()};
 fs.writeFileSync(path.join(__dirname,'review-qa.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result));await browser.close();
 if(result.failed.length||!zoom)process.exitCode=1;
})().catch(e=>{console.error(e);process.exit(1)});
