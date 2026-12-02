import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

async function desktopFixture(t, options) {
  const {page,url} = await browserPage(t);
  await page.addInitScript(({failList,seedBasket}) => {
    const questions = Array.from({length:42}, (_, i) => ({
      id:i+1, revision:1, stem_html:'<p>题干 '+(i+1)+'</p>', knowledge:[],methods:[],
    }));
    const fixture = window.fixture = {
      failList, listPages:[], batches:[], holdRefresh:false,
    };
    if (seedBasket) localStorage.setItem('qinghe-selection', JSON.stringify(questions.map(q=>q.id)));
    window.fixtureCommands = {
      metadata_get: () => ({counts:{questions:questions.length}}),
      catalog_get: () => ({sources:[]}),
      async questions_list({filter:{page,page_size}}) {
        fixture.listPages.push(page);
        if (fixture.failList) throw new Error('暂时无法读取列表');
        if (fixture.holdRefresh) await new Promise(resolve => {fixture.releaseList=resolve;});
        return {items:questions.slice((page-1)*page_size,page*page_size),total:questions.length,page,page_size};
      },
      question_get: ({id}) => questions[id-1],
      question_update({id,changes}) {
        const question = questions[id-1];
        const updated = {...question,...changes,revision:question.revision+1};
        questions[id-1] = updated;
        return updated;
      },
      questions_get_many: ({ids}) => new Promise(resolve => fixture.batches.push({ids,resolve})),
    };
  }, options);
  await page.goto(url);
  return page;
}

test('retry keeps page 1 and a slow refresh after saving preserves page 2 cards and scroll', async t => {
  const page = await desktopFixture(t,{failList:true});
  const retry = page.getByRole('button',{name:'检查连接',exact:true});
  await retry.waitFor();
  const beforeRetry = await page.evaluate(() => {
    window.fixture.failList=false;
    return window.fixture.listPages.length;
  });
  await retry.click();
  await page.locator('.question-card').first().waitFor();
  assert.deepEqual(await page.evaluate(start=>window.fixture.listPages.slice(start),beforeRetry),[1]);
  await page.getByLabel('下一页').click();
  await page.getByRole('region',{name:'题32完整题干'}).waitFor({state:'attached'});
  const card = page.locator('.question-card').nth(9);
  const beforeScroll = await card.evaluate(node => {
    node.scrollIntoView({block:'center'});
    let scroller=node.parentElement;
    while (scroller && !scroller.scrollTop) scroller=scroller.parentElement;
    window.fixture.scroller=scroller;
    window.fixture.previews=[...node.parentElement.querySelectorAll('.preview-shadow-host')];
    window.fixture.holdRefresh=true;
    return scroller?.scrollTop ?? 0;
  });
  assert.ok(beforeScroll>0);
  await card.getByRole('button',{name:'查看题目'}).click();
  const dialog=page.getByRole('dialog',{name:'题目详情'});
  await dialog.getByRole('button',{name:'内容与分类'}).click();
  await dialog.getByLabel('题干 HTML').fill('<p>新题干</p>');
  await dialog.getByRole('button',{name:'保存修改'}).click();
  await page.waitForFunction(()=>typeof window.fixture.releaseList==='function');
  await dialog.getByLabel('关闭',{exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(await page.locator('.question-grid').getAttribute('aria-busy'),'true');
  const readView = () => page.evaluate(() => ({
    intact:window.fixture.previews.every(node=>node.isConnected),
    count:window.fixture.previews.length,scroll:window.fixture.scroller.scrollTop,
  }));
  const expected={intact:true,count:16,scroll:beforeScroll};
  assert.deepEqual(await readView(),expected);
  await page.evaluate(()=>window.fixture.releaseList());
  await card.getByText('新题干',{exact:true}).waitFor();
  assert.deepEqual(await readView(),expected);
});

test('basket holds in-flight IDs across edits and order changes, invalidates and retries only affected IDs', async t => {
  const page=await desktopFixture(t,{seedBasket:true});
  await page.getByRole('region',{name:'题16完整题干'}).waitFor({state:'attached'});
  await page.getByRole('button',{name:'组卷题篮'}).click();
  await page.waitForFunction(()=>window.fixture.batches.length>0);
  await page.getByLabel('第1题分值').fill('8');
  await page.getByLabel('大题目标可写行数').fill('6');
  await page.getByRole('button',{name:'下移',exact:true}).first().click();
  const calls=()=>page.evaluate(()=>window.fixture.batches.map(call=>call.ids));
  const initialIds=Array.from({length:26},(_,i)=>i+17);
  assert.deepEqual(await calls(),[initialIds]);
  await page.evaluate(()=>window.dispatchEvent(new CustomEvent('math-questions-changed',{detail:{ids:[20]}})));
  await page.waitForFunction(()=>window.fixture.batches.length===2);
  assert.deepEqual(await calls(),[initialIds,[20]]);
  await page.evaluate(()=>{
    const [original,updated]=window.fixture.batches;
    updated.resolve([{id:20,revision:2,stem_html:'<p>最新第二十题</p>'}]);
    original.resolve(original.ids.filter(id=>id!==33).map(id=>({id,revision:1,stem_html:'<p>旧题干 '+id+'</p>'})));
  });
  const basket=page.locator('.basket-items');
  await basket.getByText('最新第二十题',{exact:true}).waitFor();
  await basket.getByText('旧题干 42',{exact:true}).waitFor();
  await basket.getByRole('button',{name:'重试题目 33',exact:true}).click();
  await page.waitForFunction(()=>window.fixture.batches.length===3);
  assert.deepEqual(await calls(),[initialIds,[20],[33]]);
  await page.evaluate(()=>window.fixture.batches[2].resolve([{id:33,revision:1,stem_html:'<p>补回第三十三题</p>'}]));
  await basket.getByText('补回第三十三题',{exact:true}).waitFor();
  assert.equal(await basket.locator('.preview-shadow-host').count(),42);
});
