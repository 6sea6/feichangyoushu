import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage, workspaceImage} from './browser.mjs';

test('library cards wrap independent figures below the text and retain single-figure placement', async t => {
  const src = `/assets/${"a".repeat(64)}.svg`;
  const group = i => `<div class="figure-group" style="width:370px"><img src="${src}"><div class="figure-caption">图${i}</div></div>`;
  const question = (id, figures) => ({id, question_type:'解答题', knowledge:[], difficulty:3,
    pages:[{id:'first', html:'<p>阅读条件并分别说明理由。</p>' + figures.map(group).join('')}]});
  const items = [question(42,[1,2,3,4]), question(99,[1])];
  const summary = '<div class="qtext continuation-summary"><p>继续探究。</p></div>';
  const caption = '备用图：标出所有满足题目条件的点，并保留辅助线。'.repeat(3);
  items[0].pages[0].html = items[0].pages[0].html.replace('图4</div>', caption + '</div>');
  items[0].pages.push(...[summary,summary,summary.replace('继续','分别')].map((html,i) => ({id:'continued-'+i,html})));
  const {page, url} = await browserPage(t, {
    questions_list: () => ({items,total:items.length,page:1,page_size:16}),
  });
  await page.route(workspaceImage(src), route => route.fulfill({contentType:'image/svg+xml',
    body:'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 260"><path d="M5 255L150 5L295 255Z" fill="none" stroke="black"/></svg>'}));
  await page.setViewportSize({width:1700,height:900});
  await page.goto(url);
  const cards = page.locator('.continuous-question');
  const groups = cards.first().locator('.continuous-figures > .figure-group');
  await groups.nth(2).locator('img').evaluate(img => img.decode());
  assert.deepEqual(await groups.locator('.figure-caption').allTextContents(), ['图1','图2','图3',caption]);
  assert.deepEqual(await cards.first().locator('.continuation-summary').allTextContents(), ['继续探究。','分别探究。']);
  const host = page.locator('.preview-shadow-host').first();
  const resize = async width => {
    await host.evaluate((el,w) => el.style.width = w + 'px', width);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  };
  // Four screen-sized images fit here, but four original slide boxes do not.
  await resize(1150);
  const positions = () => groups.evaluateAll(els => els.map(el => {
    const r = el.getBoundingClientRect(); return {x:r.x, y:r.y, right:r.right, bottom:r.bottom};
  }));
  const wide = await positions();
  const text = await cards.first().locator('.continuous-text').boundingBox();
  assert.ok(wide[0].y >= text.y + text.height);
  assert.ok(wide.every(r => r.bottom === wide[0].bottom));
  assert.ok(wide.slice(1).every((r,i) => r.x >= wide[i].right));
  const single = cards.nth(1);
  const singleText = await single.locator('.continuous-text').boundingBox();
  assert.ok((await single.locator('.continuous-figures').boundingBox()).x >= singleText.x + singleText.width);
  // Constrain the card itself, as happens in the basket and detail panes.
  await resize(600);
  const narrow = await positions();
  assert.equal(narrow[0].y, narrow[1].y);
  assert.ok(narrow[2].y >= narrow[0].bottom);
  await resize(205);
  const smallest = await positions();
  assert.ok(smallest[1].y >= smallest[0].bottom);
  assert.ok(await cards.first().evaluate(el => el.scrollWidth <= el.clientWidth));
  // At 1090px of inner width the images fit at full size with smaller gaps.
  await resize(1114);
  const restored = await positions();
  assert.ok(restored.every(r => r.bottom === restored[0].bottom));
  assert.equal(restored[0].right-restored[0].x,wide[0].right-wide[0].x);
});
