// Run against either the generated regression fixture or a production export.
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const {pathToFileURL} = require('node:url');
const [modulePath, executablePath, teacher, student, capture] = process.argv.slice(2);
const {chromium} = require(path.resolve(modulePath));
const sizes = [[1280,720],[1366,768],[1920,1080]];
async function exercise(page, id) {
  await page.evaluate(id=>courseware.goTo(id),id);
  const active = page.locator('.slide.active'), group=active.locator('.figure-group').first();
  const box=await group.boundingBox();
  const x=box.x+box.width/2, y=box.y+box.height/2;
  const initial=await group.evaluate(g=>[g.style.left,g.style.top,g.style.width]);
  await page.mouse.move(x,y); await page.mouse.down(); await page.mouse.move(x+35,y+25,{steps:6}); await page.mouse.up();
  assert.notDeepEqual(await group.evaluate(g=>[g.style.left,g.style.top]),initial.slice(0,2));
  await group.hover(); await page.mouse.wheel(0,-130);
  await page.waitForFunction(width=>document.querySelector('.active .figure-group').style.width!==width,initial[2]);
  await group.click(); await group.locator('[data-act="copy"]').click();
  assert.equal(await active.locator('[data-original="0"]').count(),1);
  await page.locator('#resetImagesBtn').click();
  assert.equal(await active.locator('[data-original="0"]').count(),0);
  assert.deepEqual(await group.evaluate(g=>[g.style.left,g.style.top,g.style.width]),initial);
  await page.locator('#penToggle').click();
  const board=await page.locator('#board').boundingBox();
  await page.mouse.move(board.x+180,board.y+220); await page.mouse.down(); await page.mouse.move(board.x+240,board.y+244,{steps:4});await page.mouse.up();
  await page.locator('#gestureBtn').click();
  const origin=await active.locator('.back-link').getAttribute('data-jump');
  await active.locator('.back-link').click();assert.equal(await page.evaluate(()=>courseware.current),origin);
  await page.evaluate(id=>courseware.goTo(id),id);
  assert.ok(await page.evaluate(()=>JSON.parse(localStorage.getItem('touch-math:'+courseware.data.id+':ink:'+courseware.current))[0].points.length>=2));
}
async function actualFonts(page) {
  const cdp=await page.context().newCDPSession(page);
  try {
    await cdp.send('DOM.enable');await cdp.send('CSS.enable');
    const {root}=await cdp.send('DOM.getDocument');
    const out={};
    for(const [kind,selector] of Object.entries({variable:'mi[data-math-role=variable]',number:'mn',
      operator:'mo:not([stretchy]):not(.parallel-symbol):not(.congruent-symbol)',relation:'.parallel-symbol,.congruent-symbol',circle:'.circled-number'})) {
      const {nodeId}=await cdp.send('DOM.querySelector',{nodeId:root.nodeId,selector:'.active .qtext :is('+selector+')'});
      if(nodeId)out[kind]=(await cdp.send('CSS.getPlatformFontsForNode',{nodeId})).fonts.filter(f=>f.glyphCount).map(f=>f.postScriptName);
    }
    return out;
  } finally {await cdp.detach();}
}
async function touchAndSave(page,id) {
  const active=page.locator('.slide.active'), group=active.locator('.figure-group').first();
  const cdp=await page.context().newCDPSession(page);
  await page.evaluate(id=>courseware.goTo(id),id);
  const box=await group.boundingBox(), y=box.y+box.height/2, x=box.x+box.width/2;
  const initial=await group.evaluate(g=>parseFloat(g.style.width));
  const touch=(type,radius)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints:radius?[{x:x-radius,y,id:1},{x:x+radius,y,id:2}]:[]});
  await touch('touchStart',22); await touch('touchMove',30); await touch('touchMove',40); await touch('touchEnd',0);
  await page.waitForFunction(initial=>parseFloat(document.querySelector('.active .figure-group').style.width)>initial+5,initial);
  const width=await group.evaluate(g=>g.style.width);
  await cdp.detach();
  const downloadPromise=page.waitForEvent('download');
  await page.locator('#exportBtn').click();
  const download=await downloadPromise, dir=fs.mkdtempSync(path.join(require('node:os').tmpdir(),'answer-reopen-'));
  const saved=path.join(dir,'lesson.html');await download.saveAs(saved);
  await page.evaluate(()=>localStorage.clear());
  await page.goto(pathToFileURL(saved).href);
  await page.waitForFunction(()=>!!window.courseware);
  await page.evaluate(id=>courseware.goTo(id),id);
  assert.equal(await group.evaluate(g=>g.style.width),width);
  assert.ok(await page.evaluate(()=>JSON.parse(document.querySelector('#portable-state').textContent).ink[courseware.current]?.length));
  fs.unlinkSync(saved);fs.rmdirSync(dir);
}
async function verifyFixture(page, teacher, rows) {
  assert.deepEqual([...new Set(rows.map(r=>r.fontsize))].sort(),[30,35]);
  assert.ok(rows.some(r=>r.id.includes('-cont-')));
  // Change only the synthetic source identity, then compare the measured layout.
  const original = fs.readFileSync(teacher,'utf8');
  assert.ok(original.includes('renamed-'));
  const dir=fs.mkdtempSync(path.join(require('node:os').tmpdir(),'answer-identity-'));
  const file=path.join(dir,'different.html');
  try {
    fs.writeFileSync(file,original.replaceAll('renamed-','other-source-'));
    await page.goto(pathToFileURL(file).href);
    await page.waitForFunction(()=>!!window.courseware);
    for (const row of rows) {
      await page.evaluate(id=>courseware.goTo(id),row.id.replace('renamed-','other-source-'));
      const measured=await page.evaluate(async()=>{
        const result=await courseware.inspectLayout(), slide=document.querySelector('.active.slide');
        return [slide.id,parseInt(getComputedStyle(slide.querySelector('.qtext')).fontSize),result.passed,result.figures.map(f=>f.image)];
      });
      assert.deepEqual(measured,[row.id.replace('renamed-','other-source-'),row.fontsize,true,row.figures.map(f=>f.image)]);
    }
  } finally {fs.unlinkSync(file);fs.rmdirSync(dir);}
}
async function run() {
  const browser=await chromium.launch({headless:true,executablePath});
  try {
    const results=[], network=[], errors=[];
    for(const [width,height] of sizes) {
      const context=await browser.newContext({viewport:{width,height},hasTouch:true,offline:true});
      const page=await context.newPage();
      page.on('pageerror',error=>errors.push(String(error)));
      page.on('request',r=>{if(/^https?:/.test(r.url()))network.push(r.url())});
      await page.goto(pathToFileURL(path.resolve(teacher)).href);
      await page.waitForFunction(()=>!!window.courseware);
      const ids=await page.evaluate(()=>{
        const chain=[],pages=courseware.data.pages;
        let id=Object.keys(pages).find(k=>pages[k].kind==='question'&&!pages[k].prev);
        while(id){if(chain.includes(id))throw Error('cyclic order');chain.push(id);id=pages[id].next}
        return chain.filter(id=>JSON.parse(document.getElementById('packed-page-'+id).textContent).includes(' answer-slide'));
      });
      assert.ok(ids.length);
      for(const [index,id] of ids.entries()) {
        await page.evaluate(id=>courseware.goTo(id),id);
        const row=await page.evaluate(async()=>{
          const report=await courseware.inspectLayout(),s=document.querySelector('.slide.active'),q=s.querySelector('.qtext');
          const cs=getComputedStyle(q);
          const buttons=[...document.querySelectorAll('#toolbar button,#prevBtn,#nextBtn,.active .back-link')].filter(e=>e.getBoundingClientRect().width);
          const dims=buttons.map(b=>{const r=b.getBoundingClientRect();return Math.min(r.width,r.height)});
          const glyphs=[...q.querySelectorAll('mi,mn,mo,mtext')];
          const sample=el=>el?{text:el.textContent,font:getComputedStyle(el).fontFamily,style:getComputedStyle(el).fontStyle}:null;
          const braces=glyphs.filter(m=>m.textContent==='{'&&m.nextElementSibling?.localName==='mtable')
            .map(m=>m.getBoundingClientRect().height/m.nextElementSibling.getBoundingClientRect().height);
          const gap=o=>o.nextElementSibling.getBoundingClientRect().left-o.getBoundingClientRect().right;
          const signs=glyphs.filter(m=>m.localName==='mo'&&/^[−-]$/.test(m.textContent)&&m.nextElementSibling);
          return {id:s.id,question:s.dataset.questionId,title:s.querySelector('.slide-title').textContent, counter:document.querySelector('#pageCounter').textContent,
            origin:s.querySelector('.back-link').dataset.jump,fontsize:parseInt(cs.fontSize),overflow:cs.overflowY,
            excess:q.scrollHeight-q.clientHeight,minButton:Math.min(...dims),passed:report.passed,issues:report.issues,figures:report.figures,
            key:q.querySelector('.answer-key')?.textContent,braces,variable:sample(glyphs.find(m=>m.dataset.mathRole==='variable')),
            number:sample(glyphs.find(m=>m.localName==='mn')),relation:sample(glyphs.find(m=>m.matches('.parallel-symbol,.congruent-symbol'))),
            prefix:signs.filter(m=>m.getAttribute('form')==='prefix').map(gap),binary:signs.filter(m=>m.getAttribute('form')!=='prefix').map(gap)};
        });
        if(width===1920){
          row.actualFonts=await actualFonts(page);
          if(row.actualFonts.variable?.length)assert.ok(row.actualFonts.variable.some(f=>/TimesNewRoman.*Italic/i.test(f)),JSON.stringify(row.actualFonts));
          if(row.actualFonts.number?.length)assert.ok(row.actualFonts.number.some(f=>/TimesNewRoman/i.test(f)),JSON.stringify(row.actualFonts));
        }
        results.push({width,height,...row});
        if(capture && width===1920){fs.mkdirSync(capture,{recursive:true});row.capture=path.join(capture,String(index+1).padStart(2,'0')+'-'+id+'.png');await page.screenshot({path:row.capture});}
        assert.ok(row.passed,JSON.stringify(row));
        assert.ok([35,30].includes(row.fontsize)&&row.excess<=1&&!['scroll','auto'].includes(row.overflow),JSON.stringify(row));
        assert.ok(row.minButton>=43.99,'undersized control '+row.minButton);
        if(row.key)assert.match(row.key,/^(?:答案|【答案】)/);
        for(const ratio of row.braces)assert.ok(ratio>=0.90,'short brace '+JSON.stringify(row));
        if(row.variable){assert.match(row.variable.font,/Times New Roman/);assert.equal(row.variable.style,'italic');}
        if(row.number){assert.match(row.number.font,/Times New Roman/);assert.equal(row.number.style,'normal');}
        if(row.relation)assert.match(row.relation.font,/SimSun|宋体|Noto Serif SC/i);
        const origin=row.origin;
        await page.locator('.active .back-link').click();
        assert.equal(await page.evaluate(()=>courseware.current),origin);
      }
      const illustrated = results.filter(r => r.width === width && r.figures.length);
      for (const row of width === 1920 ? illustrated : illustrated.slice(0,1)) {
        await exercise(page,row.id);
      }
      if (width === 1920 && illustrated.length) await touchAndSave(page,illustrated[0].id);
      if (width === 1920 && process.argv.includes('--fixture')) {
        await verifyFixture(page,teacher,results.filter(r=>r.width===width));
      }
      await page.goto(pathToFileURL(path.resolve(student)).href);
      await page.waitForFunction(()=>!!window.courseware);
      assert.equal(await page.evaluate(async()=>{await courseware.materializeAll();return document.querySelectorAll('.answer-slide,.answer-key,[data-answer-source]').length}),0);
      await context.close();
    }
    const unary=results.flatMap(r=>r.prefix), binary=results.flatMap(r=>r.binary);
    if(unary.length&&binary.length)assert.ok(Math.min(...unary)+1<Math.max(...binary),'unary and binary spacing');
    assert.deepEqual(network,[]);assert.deepEqual(errors,[]);
    if(capture)fs.writeFileSync(path.join(capture,'metrics.json'),JSON.stringify({version:browser.version(),results},null,2));
    console.log(JSON.stringify({pages:results.length/3,checks:results.length,version:browser.version(),figures:results.filter(r=>r.width===1920).reduce((n,r)=>n+r.figures.length,0),network:network.length}));
  } finally {await browser.close();}
}
run().catch(e=>{console.error(e);process.exitCode=1});
