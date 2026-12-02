import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';
import path from 'node:path';
import {browserPage} from './browser.mjs';

test('previews sanitize raw content, preserve MathML and scope managed assets per immutable question', async t => {
  const {page, url} = await browserPage(t);
  await page.route('**/empty-preview-test', route => route.fulfill({contentType:'text/html', body:'<main></main>'}));
  await page.goto(url + 'empty-preview-test');
  const result = await page.evaluate(async () => {
    const {prepareContinuousQuestion, preparePreview, mountPreview, previewMarkup} = await import('/src/continuousPreview.ts');
    const src = '/assets/' + 'a'.repeat(64) + '.svg';
    const rows = ['①','②'].map(label => `<mtr><mtd><mi>x</mi><mo>=</mo><mn>1</mn><mtext>${label}</mtext></mtd></mtr>`).join('');
    const incoming = `<div class="continuous-question"><p onclick="">阅读条件</p><math><mtable>${rows}</mtable></math>
      <div class="figure-group"><img src="${src}"></div><img src="https://example.invalid/test.png">
      <span data-preview-reference-px="99">保持正文</span><script type="application/json">{}</script></div>`;
    const q = {id:1,revision:1,pages:[{id:'page',html:incoming}],
      course_layout:[{id:'page',figures:[{id:'f',src}]}],
      print_layout:{figures:[{id:'f',role:'composite',panel_grid:{rows:1,columns:2}}]}};
    const before = JSON.stringify(q);
    const inspect = preview => {
      const node = document.createElement('div');
      mountPreview(node, preview);
      return {
        source:node.querySelector('.figure-group img')?.getAttribute('src'),
        unsafe:!!node.querySelector('script,[onclick],img[src^="https:"],span[data-preview-reference-px]'),
        panel:node.querySelector('.figure-group img')?.getAttribute('data-preview-panel-columns'),
        mathCells:node.querySelectorAll('mtable mtd').length,
        text:node.textContent,
      };
    };
    const workspace = prepareContinuousQuestion(q);
    const same = workspace === prepareContinuousQuestion({...q}) && preparePreview(workspace) === workspace;
    const editedLayout = prepareContinuousQuestion({...q, print_layout:{figures:[{id:'f',role:'diagram'}]}});
    const previewId = 'b'.repeat(32);
    const packageVersion = prepareContinuousQuestion(q, previewId);
    const draft = prepareContinuousQuestion({...q,pages:[{id:'page',html:'<p>本次编辑</p>'}]});
    const fake = {...workspace,html:'<p>伪造对象</p>'};
    return {raw:inspect(preparePreview(incoming)), workspace:inspect(workspace), packageVersion:inspect(packageVersion),
      invalidScope:inspect(prepareContinuousQuestion(q,'broken')).source, draft:inspect(draft).text,
      same, editedPanel:inspect(editedLayout).panel, unchanged:before===JSON.stringify(q),
      forged:previewMarkup(fake), fakeText:inspect(preparePreview(fake)).text};
  });
  const filename = 'a'.repeat(64) + '.svg';
  for (const parsed of [result.raw,result.workspace,result.packageVersion]) {
    assert.equal(parsed.unsafe,false);
    assert.equal(parsed.mathCells,4);
  }
  assert.equal(result.workspace.panel,'2');
  assert.equal(result.packageVersion.panel,'2');
  assert.equal(result.raw.source,'http://math-assets.localhost/workspace/' + filename);
  assert.equal(result.workspace.source,result.raw.source);
  assert.equal(result.packageVersion.source,'http://math-assets.localhost/preview/' + 'b'.repeat(32) + '/' + filename);
  assert.equal(result.invalidScope,'/assets/' + filename);
  assert.equal(result.draft,'本次编辑');
  assert.equal(result.same,true);
  assert.equal(result.editedPanel,null);
  assert.equal(result.unchanged,true);
  assert.equal(result.forged,'');
  assert.equal(result.fakeText,'暂无内容');
});

test('rendered library previews preserve image proportions and choose complete text-option rows on resize', async t => {
  const options = text => Array.from('ABCD', label =>
    `<p class="option"><span class="option-label">${label}.</span><span>${text}</span></p>`).join('');
  const figure = (w,h,caption,attrs='') => `<div class="figure-group" ${attrs}>
    <svg viewBox="0 0 ${w} ${h}"><rect x="1" y="1" width="${w-2}" height="${h-2}" fill="white" stroke="black"/>
      <path d="M12 ${h-12} L${w/2} 12 L${w-12} ${h-12} Z" fill="none" stroke="black" stroke-width="2"/>
      ${attrs ? `<path d="M0 ${h/2} H${w} M${w/2} 0 V${h}" fill="none" stroke="black"/>` : ''}</svg>
    <div class="figure-caption">${caption}</div></div>`;
  const items = [
    figure(300,200,'甲') + figure(200,300,'乙') + figure(300,180,'丙'),
    figure(600,400,'组合图','data-print-role="composite" data-print-panel-rows="2" data-print-panel-columns="2"'),
    options('相等'), options('在同一平面内的两条直线相交所成的角'),
  ].map((body,index) => ({id:index+1,revision:1,question_type:'解答题',knowledge:[],methods:[],
    stem_html:'<p>请根据下列条件作答。</p>' + body}));
  const {page, url} = await browserPage(t, {
    questions_list: () => ({items,total:items.length,page:1,page_size:16}),
  });
  await page.setViewportSize({width:1700,height:1050});
  await page.goto(url);
  const host = page.locator('.preview-shadow-host');
  await host.nth(3).waitFor();
  const evidenceDir = process.env.PREVIEW_QA_DIR;
  if (evidenceDir) await mkdir(evidenceDir,{recursive:true});
  const measure = async (width, label) => {
    await host.evaluateAll((els,w) => {
      for (const el of els) el.style.width = w + 'px';
    },width);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() =>
      requestAnimationFrame(() => requestAnimationFrame(resolve)))));
    const metrics = await host.evaluateAll(els => {
      const box = el => {
        const {left,top,right,bottom,width,height} = el.getBoundingClientRect();
        return {left,top,right,bottom,width,height};
      };
      return els.map(el => {
        const q = el.shadowRoot.querySelector('.continuous-question');
        return {question:box(q),text:box(q.querySelector('.continuous-text')),scrollWidth:q.scrollWidth,
          images:Array.from(q.querySelectorAll('.figure-group svg'), box),
          captions:Array.from(q.querySelectorAll('.figure-caption'), e => e.textContent),
          options:Array.from(q.querySelectorAll('p.option'), box)};
      });
    });
    if (evidenceDir && label !== 'restored') {
      for (let i = 0; i < metrics.length; i++) {
        await host.nth(i).screenshot({path:path.join(evidenceDir,`${label}-${i+1}.png`),
          style:'.app .window-topbar,.library-filters{visibility:hidden!important}'});
      }
    }
    return metrics;
  };
  const wide = await measure(1380,'wide');
  const narrow = await measure(215,'narrow');
  const restored = await measure(1380,'restored');
  const rows = options => new Set(options.map(el => Math.round(el.top))).size;
  for (const cards of [wide,narrow,restored]) {
    for (const card of cards) assert.ok(card.scrollWidth <= card.question.width + 1);
    assert.deepEqual(cards[0].captions,['甲','乙','丙']);
    for (const [i,ratio] of [1.5,2/3,5/3].entries()) {
      const img = cards[0].images[i];
      assert.ok(Math.abs(img.width/img.height-ratio)<0.01);
      assert.ok(img.top >= cards[0].text.bottom-1);
    }
    assert.ok(Math.abs(cards[1].images[0].width/cards[1].images[0].height-1.5)<0.01);
    for (const card of cards.slice(2)) {
      assert.equal(card.options.length,4);
      for (let i=1;i<4;i++) {
        const prev = card.options[i-1], next = card.options[i];
        assert.ok(next.left >= prev.right-1 || next.top >= prev.bottom-1);
      }
    }
  }
  assert.ok(wide[0].images.every(img=>Math.abs(img.bottom-wide[0].images[0].bottom)<1));
  assert.ok(narrow[0].images[1].top >= narrow[0].images[0].bottom);
  assert.ok(wide[1].images[0].left >= wide[1].text.right);
  assert.ok(narrow[1].images[0].top >= narrow[1].text.bottom);
  assert.ok(Math.abs(wide[1].images[0].width-530)<1);
  assert.ok(narrow[1].images[0].width<215);
  assert.equal(rows(wide[2].options),1);
  assert.equal(rows(narrow[2].options),2);
  assert.equal(rows(wide[3].options),1);
  assert.equal(rows(narrow[3].options),4);
  for(let i=0;i<2;i++) assert.deepEqual(restored[i].images.map(img=>img.width),wide[i].images.map(img=>img.width));
});
