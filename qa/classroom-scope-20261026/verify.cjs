const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const crypto=require('node:crypto');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const hash=bytes=>crypto.createHash('sha256').update(bytes).digest('hex');
const read=file=>{
 const html=fs.readFileSync(file,'utf8');
 const data=JSON.parse(html.match(/<script[^>]+id="course-data"[^>]*>(.*?)<\/script>/s)[1]);
 const pages=Object.fromEntries([...html.matchAll(/<script[^>]+id="packed-page-([^"]+)"[^>]*>(.*?)<\/script>/gs)].map(([,id,body])=>[id,JSON.parse(body)]));
 const images=[...html.matchAll(/<script[^>]+id="packed-asset-[^"]+"[^>]*>(.*?)<\/script>/gs)].map(([,bytes])=>hash(Buffer.from(bytes,'base64'))).sort();
 return {data,pages,images};
};
(async()=>{
 const proof=JSON.parse(fs.readFileSync(path.join(__dirname,'input-proof.json'),'utf8'));
 const result=JSON.parse(fs.readFileSync(path.join(__dirname,'preview','preview-result.json'),'utf8'));
 const file=result.exports.html.saved_path;
 const before=read(proof.feedback),after=read(file);
 assert.equal(hash(fs.readFileSync(proof.feedback)),proof.original_sha256);
 assert.deepEqual(after.data.counts,before.data.counts);
 assert.deepEqual(after.images,before.images);
 assert.equal(Object.values(after.data.pages).filter(p=>p.kind!=='question').length,1);
 assert.equal(after.data.pages[after.data.root].kind,'lesson');
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{
  const page=await browser.newPage({viewport:{width:1600,height:900}});const errors=[];
  page.on('pageerror',error=>errors.push(error.message));
  await page.goto(pathToFileURL(file).href);await page.waitForFunction(()=>!!window.courseware);
  assert.equal(await page.locator('.slide.active h1').innerText(),before.data.title);
  assert.equal(await page.locator('.slide.active button.card').count(),0);
  assert.equal(await page.locator('.slide.active .links button').count(),25);
  await page.screenshot({path:path.join(__dirname,'directory-1600.png')});
  await page.setViewportSize({width:1366,height:768});
  await page.screenshot({path:path.join(__dirname,'directory-1366.png')});
  assert.equal(await page.locator('.slide.active .links button').count(),25);
  await page.setViewportSize({width:1600,height:900});
  for(let index=0;index<25;index++){
   const button=page.locator('.slide.active .links button').nth(index);
   const target=await button.getAttribute('data-jump');await button.click();
   assert.equal(await page.evaluate(()=>window.courseware.current),target);
   assert.equal(after.data.pages[target].parent,after.data.root);
   await page.locator('.slide.active .back-link').click();
   assert.equal(await page.evaluate(()=>window.courseware.current),after.data.root);
  }
  const texts=async snapshot=>page.evaluate(snapshot=>Object.entries(snapshot.data.pages).filter(([,p])=>p.kind==='question').map(([id])=>{
   const doc=new DOMParser().parseFromString(snapshot.pages[id],'text/html');
   doc.querySelectorAll('.slide-head,.back-link,.fig-tools,script,style').forEach(n=>n.remove());
   return doc.body.textContent.replace(/\s+/g,' ').trim();
  }).sort(),snapshot);
  assert.deepEqual(await texts(after),await texts(before));
  let checkedImages=0;
  for(const [id,info] of Object.entries(after.data.pages).filter(([,p])=>p.kind==='question')){
   await page.evaluate(id=>window.courseware.goTo(id),id);
   for(const image of await page.locator('.slide.active img').all()){
    await image.evaluate(img=>img.decode());assert.ok(await image.evaluate(img=>img.naturalWidth>0));checkedImages++;
   }
  }
  await page.evaluate(()=>window.courseware.goTo(window.courseware.data.root));
  assert.deepEqual(errors,[]);
  fs.writeFileSync(path.join(__dirname,'verification.json'),JSON.stringify({source_revision:result.source_revision,questions:25,pages:after.data.counts.pages,figures:after.data.counts.figures,
   root:'selected lesson directly',all_question_buttons_and_return:true,question_text_unchanged:true,packed_assets_unchanged:true,original_html_unchanged:true,decoded_image_instances:checkedImages,errors,
   scope:'normal native course preview in an independent temporary workspace; current selected records read-only; no Word/PDF layout changes'},null,2));
  console.log('PASS actual selected lesson: direct 25-question directory, all return links, unchanged 35 pages and 34 figures');
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
