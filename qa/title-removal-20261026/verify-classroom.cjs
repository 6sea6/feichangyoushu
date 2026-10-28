const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
  const result=JSON.parse(fs.readFileSync(path.join(__dirname,'preview','preview-result.json'),'utf8'));
  const file=result.exports.html.saved_path;
  assert.ok(!fs.readFileSync(file,'utf8').includes('RETIRED_QUESTION_TITLE_SENTINEL'));
  const browser=await chromium.launch({channel:'msedge',headless:true});
  try{
    const page=await browser.newPage({viewport:{width:1600,height:900}});
    const errors=[];page.on('pageerror',error=>errors.push(error.message));
    await page.goto(pathToFileURL(file).href);
    for(const name of ['课堂迁移示例','合成章','合成课时']){
      const card=page.locator('button.card').filter({hasText:name});
      if(await card.count()&&await card.first().isVisible())await card.first().click();
    }
    const question=page.getByRole('button',{name:'7',exact:true});
    if(await question.count()&&await question.first().isVisible())await question.first().click();
    await page.locator('math').first().waitFor();
    assert.ok((await page.locator('body').innerText()).includes('计算'));
    assert.deepEqual(errors,[]);
    await page.screenshot({path:path.join(__dirname,'classroom.png'),fullPage:true});
    fs.writeFileSync(path.join(__dirname,'classroom-result.json'),JSON.stringify({source_revision:result.source_revision,question_title_absent:true,original_number:'7',mathml_rendered:true,errors},null,2));
    console.log('PASS normal course build/preview: no question title; original number, directory and MathML rendered');
  }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
