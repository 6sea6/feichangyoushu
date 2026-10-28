const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const result=JSON.parse(fs.readFileSync(path.join(__dirname,'preview-final','preview-result.json'),'utf8'));
 const file=result.exports.html.saved_path;
 const html=fs.readFileSync(file,'utf8');
 const data=JSON.parse(html.match(/<script[^>]+id="course-data"[^>]*>(.*?)<\/script>/s)[1]);
 const questions=Object.entries(data.pages).filter(([,p])=>p.kind==='question');
 assert.equal(questions.length,3);
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{
  const page=await browser.newPage({viewport:{width:1600,height:900}});const errors=[];
  page.on('pageerror',e=>errors.push(e.message));const texts=[];let images=0;
  await page.goto(pathToFileURL(file).href);
  await page.waitForFunction(()=>!!window.courseware);
  for(const [index,[id]] of questions.entries()){
   await page.evaluate(id=>window.courseware.goTo(id),id);
   await page.locator('body').waitFor();
   texts.push(await page.locator('body').innerText());
   for(const image of await page.locator('img:visible').all()){
    await image.evaluate(img=>img.decode());
    assert.ok(await image.evaluate(img=>img.naturalWidth>0));images++;
   }
   await page.screenshot({path:path.join(__dirname,`question-${index+1}.png`)});
  }
  assert.ok(texts.some(t=>t.includes('本地修改正文')));
  assert.ok(texts.some(t=>t.includes('合成正文')));
  assert.ok(texts.some(t=>t.includes('无目录题目')));
  assert.ok(images>=1);assert.deepEqual(errors,[]);
  fs.writeFileSync(path.join(__dirname,'render-result.json'),JSON.stringify({questions:3,edited_body:true,semantic_figure:true,uncatalogued_body:true,images,errors,source_revision:result.source_revision},null,2));
  console.log('PASS exported ZIP -> normal native course preview -> three rendered classroom questions');
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
