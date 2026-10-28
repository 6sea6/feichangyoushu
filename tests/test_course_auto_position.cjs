// Browser regression for the shared classroom rule. Pass a normal HTML export.
const {chromium}=require('playwright'),assert=require('assert/strict');
const path=require('path'),fs=require('fs'),os=require('os'),{pathToFileURL}=require('url');
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{
  const context=await browser.newContext({viewport:{width:1366,height:768},acceptDownloads:true});await context.setOffline(true);
  const p=await context.newPage(),errors=[];p.on('pageerror',e=>errors.push(e.message));
  await p.goto(pathToFileURL(path.resolve(process.argv[2])).href);await p.waitForFunction(()=>window.courseware);
  const id=await p.evaluate(()=>Object.keys(courseware.data.pages).find(id=>JSON.parse(document.getElementById('packed-page-'+id).textContent).includes('data-auto-position="lower-right"')));
  await p.evaluate(id=>courseware.goTo(id),id);await p.evaluate(()=>document.fonts.ready);
  const top=()=>p.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.top));
  async function sample(content,identity){
   await p.evaluate(({content,identity,id})=>{
    const slide=document.querySelector('.slide.active'),g=slide.querySelector('.figure-group');
    slide.querySelector('.qtext').innerHTML=content;g.dataset.figureId=identity;
    delete g.dataset.autoPositioned;g.style.top='350px';courseware.goTo(id);
   },{content,identity,id});
   return top();
  }
  const short='<p style="position:absolute;left:0;top:240px">短文字</p>';
  assert.equal(await sample(short,'short'),350); // Same vertical band, left of figure.
  const long='<p style="position:absolute;left:640px;top:240px">这里有需要避让的文字</p>';
  const pushed=await sample(long,'long');assert(pushed>350);
  assert.equal(await sample(long,'renamed'),pushed);
  const formula='<p style="position:absolute;left:640px;top:230px"><math display="inline"><mfrac><mi>x</mi><mi>y</mi></mfrac></math></p>';
  assert(await sample(formula,'formula')>350);
  await sample(long,'saved');
  await p.evaluate(()=>{const g=document.querySelector('.slide.active .figure-group');g.style.top='455px'});
  await p.evaluate(id=>courseware.goTo(id),id);assert.equal(await top(),455);
  const temporary=fs.mkdtempSync(path.join(os.tmpdir(),'course-400-'));
  try{
   const pending=p.waitForEvent('download');await p.locator('#exportBtn').click();
   const download=await pending,saved=path.join(temporary,'saved.html');await download.saveAs(saved);
   const reopened=await browser.newContext({viewport:{width:1366,height:768}});await reopened.setOffline(true);
   const page=await reopened.newPage();await page.goto(pathToFileURL(saved).href);await page.waitForFunction(()=>window.courseware);await page.evaluate(id=>courseware.goTo(id),id);
   assert.equal(await page.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.top)),455);
   await page.locator('#resetImagesBtn').click();
   assert.equal(await page.locator('.slide.active .figure-group').evaluate(g=>parseFloat(g.style.top)),pushed);
   await reopened.close();
  }finally{fs.rmSync(temporary,{recursive:true,force:true})}
  assert.deepEqual(errors,[]);console.log('PASS: left whitespace, text/math collision, renamed identity, saved move and reset; offline');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
