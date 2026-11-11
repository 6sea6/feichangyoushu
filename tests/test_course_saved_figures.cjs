// Pass a normal classroom HTML export with at least one original figure.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {chromium} = require('playwright');

(async () => {
 const browser = await chromium.launch({channel:'msedge'});
 const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'classroom-saved-figures-'));
 try {
  const context = await browser.newContext({acceptDownloads:true, viewport:{width:1366,height:768}});
  await context.setOffline(true);
  const url = pathToFileURL(path.resolve(process.argv[2])).href;
  const page = await context.newPage();
  await page.goto(url);
  const id = await page.evaluate(() => Object.keys(courseware.data.pages).find(id => {
   const markup = JSON.parse(document.getElementById('packed-page-'+id).textContent);
   return markup.includes('data-original="1"')&&!markup.includes('class="source-panel"');
  }));
  assert(id, 'The export needs an ordinary page with an original figure');
  const originals = page.locator('.slide.active .figure-group[data-original="1"]');
  await page.evaluate(id => {
   localStorage.setItem('touch-math:'+courseware.data.id+':figures:'+id, '[]');
   courseware.goTo(id);
  }, id);
  const ids = await originals.evaluateAll(groups => groups.map(g => g.dataset.figureId));
  assert(ids.length > 0, 'An empty old snapshot must preserve current originals');

  const top = await page.evaluate(async () => {
   await courseware.inspectLayout?.();
   const original = document.querySelector('.slide.active .figure-group[data-original="1"]');
   const saved = original.cloneNode(true);
   saved.querySelector('img').removeAttribute('src');
   const top = parseFloat(saved.style.top)+12;
   saved.style.top = top+'px';
   const removed = saved.cloneNode(true);
   removed.dataset.figureId = 'removed-original-test';
   const copy = saved.cloneNode(true);
   copy.dataset.figureId = 'user-copy-test';
   copy.dataset.original = '0';
   const prefix = 'touch-math:'+courseware.data.id+':';
   localStorage.setItem(prefix+'figures:'+courseware.current, JSON.stringify([saved,removed,copy].map(g=>g.outerHTML)));
   localStorage.setItem(prefix+'ink:'+courseware.current, JSON.stringify([{color:'#111111',width:3,points:[{x:200,y:500}]}]));
   return top;
  });
  const restored = await context.newPage();
  await restored.goto(url+'#page='+encodeURIComponent(id));
  const restoredOriginals = restored.locator('.slide.active .figure-group[data-original="1"]');
  assert.deepEqual(await restoredOriginals.evaluateAll(groups => groups.map(g => g.dataset.figureId)), ids);
  assert.equal(await restoredOriginals.first().evaluate(g => parseFloat(g.style.top)), top);
  assert.equal(await restored.locator('.slide.active .figure-group[data-original="0"]').count(), 1);
  const pending = restored.waitForEvent('download');
  await restored.locator('#exportBtn').click();
  const exported = path.join(directory, 'saved.html');
  await (await pending).saveAs(exported);

  const clean = await browser.newContext({viewport:{width:1366,height:768}});
  await clean.setOffline(true);
  const reopened = await clean.newPage();
  await reopened.goto(pathToFileURL(exported).href);
  await reopened.evaluate(id => courseware.goTo(id), id);
  const savedState = await reopened.evaluate(() => JSON.parse(document.querySelector('#portable-state').textContent));
  assert.equal(savedState.ink[id].length, 1);
  assert.equal(await reopened.locator('.slide.active .figure-group').count(), ids.length+1);
  console.log('PASS: empty and partial saved states, moved original, removed original, copy and ink after export');
 } finally {
  await browser.close();
  fs.rmSync(path.join(directory, 'saved.html'), {force:true});
  fs.rmdirSync(directory);
 }
})().catch(error => {console.error(error);process.exitCode=1});
