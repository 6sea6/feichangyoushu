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
  assert.ok(narrow[1].images[0].width<=215);
  assert.equal(rows(wide[2].options),1);
  assert.equal(rows(narrow[2].options),2);
  assert.equal(rows(wide[3].options),1);
  assert.equal(rows(narrow[3].options),4);
  for(let i=0;i<2;i++) assert.deepEqual(restored[i].images.map(img=>img.width),wide[i].images.map(img=>img.width));
});

test('four graphic choices share a fixed screen ceiling and centered rows across identities and widths', async t => {
  const ratios = [2, 1, 1.5, .8];
  const options = (prefix, level) => ratios.map((r,i) =>
    `<figure class="figure-group option-figure" data-figure-id="${prefix}-${i}" data-print-complexity="${level}" style="width:410px">
       <svg viewBox="0 0 ${100*r} 100"><rect width="30" height="25"/></svg><figcaption>${'ABCD'[i]}</figcaption></figure>`).join('');
  const q = (id,content) => ({id,revision:1,question_type:'选择题',difficulty:2,knowledge:[],methods:[],stem_html:content});
  const items = [q(801,options('old','simple')),q(24,'<div class="options graphic-options">'+options('other','complex')+'</div>'),
    q(51,'<p>文字</p><div class="figure-group" style="width:410px;min-width:410px;left:800px"><svg viewBox="0 0 190 150"><path d="M0 0L50 50"/></svg><figcaption>一段超出图宽、需要自动换行的完整图注，用于核对正文和边界。</figcaption></div>')];
  const {page,url} = await browserPage(t,{questions_list:()=>({items,total:3,page:1,page_size:16})});
  await page.setViewportSize({width:1600,height:900});
  await page.goto(url);
  const hosts=page.locator('.question-card .preview-shadow-host');
  await hosts.nth(2).waitFor();
  const metric = async width => {
    await hosts.evaluateAll((nodes,w)=>nodes.forEach(el=>el.style.width=w+'px'),width);
    await page.evaluate(async()=>{for(let i=0;i<3;i++)await new Promise(requestAnimationFrame);});
    return hosts.evaluateAll(nodes=>nodes.slice(0,2).map(el=>{
      const root=el.shadowRoot,group=root.querySelector('.four-figure-options'),outer=group.getBoundingClientRect();
      const box=n=>{const r=n.getBoundingClientRect();return [r.width,r.height,r.x+r.width/2,r.y+r.height/2];};
      return {mid:outer.x+outer.width/2,cells:[...group.children].map(c=>({image:box(c.querySelector('svg')),label:box(c.querySelector('figcaption'))}))};
    }));
  };
  const check=(rows,columns,upper)=>{
    for(const row of rows) {
      assert.equal(row.cells.length,4);
      for(let i=0;i<4;i++){
        const {image:[w,h,x,y],label}=row.cells[i],first=row.cells[i-i%columns];
        assert.ok(Math.abs(w/h-ratios[i])<.01 && Math.abs(Math.max(w,h)-upper)<1);
        assert.ok(Math.abs(x-label[2])<1 && Math.abs(y-first.image[3])<1 && Math.abs(label[3]-first.label[3])<1);
        assert.ok(label[3]>y+h/2);
        if(i%columns===columns-1)assert.ok(Math.abs((first.image[2]+x)/2-row.mid)<1);
        if(i>=columns)assert.ok(y>row.cells[i-columns].label[3]);
      }
    }
  };
  const wide=await metric(980);check(wide,4,170);
  const narrow=await metric(260);check(narrow,2,(260-14)/2);
  const restored=await metric(980);check(restored,4,170);
  for(let i=0;i<2;i++)assert.deepEqual(restored[i].cells.map(c=>c.image[0]),wide[i].cells.map(c=>c.image[0]));
  const edge=await hosts.nth(2).evaluate(el=>{
    const root=el.shadowRoot,q=root.querySelector('.continuous-question').getBoundingClientRect(),
      text=root.querySelector('.continuous-text').getBoundingClientRect(),img=root.querySelector('svg').getBoundingClientRect();
    return [q.left-el.getBoundingClientRect().left,q.right-img.right,img.left-text.right];
  });
  assert.ok(Math.abs(edge[0])<1 && Math.abs(edge[1])<1 && edge[2]>=17);
  // Raw source comparisons render without scripts or a ResizeObserver.
  await page.evaluate(async raw=>{
    const {preparePreview,previewMarkup}=await import('/src/continuousPreview.ts');
    const {iframePreviewCss}=await import('/src/previewStyles.ts');
    const frame=document.createElement('iframe');frame.title='four option source';frame.width='900';frame.sandbox='';
    frame.srcdoc='<style>'+iframePreviewCss+'</style>'+previewMarkup(preparePreview(raw));
    document.body.append(frame);
  },items[1].stem_html);
  const source=page.frameLocator('iframe[title="four option source"]');
  const raw=source.locator('.four-figure-options');
  await raw.waitFor();
  const rawRow=()=>raw.evaluate(group=>{
    const r=group.getBoundingClientRect(),box=e=>{const b=e.getBoundingClientRect();return [b.width,b.height,b.x+b.width/2,b.y+b.height/2];};
    return {mid:r.x+r.width/2,cells:[...group.children].map(c=>({image:box(c.querySelector('svg')),label:box(c.querySelector('figcaption'))}))};
  });
  check([await rawRow()],4,170);
  await page.locator('iframe[title="four option source"]').evaluate(e=>e.width='260');
  await page.locator('iframe[title="four option source"]').scrollIntoViewIfNeeded();
  const rawWidth=await raw.evaluate(e=>e.clientWidth);
  check([await rawRow()],2,(rawWidth-14)/2);
});
