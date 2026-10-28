const fs=require('node:fs'),path=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const root=__dirname,dir=path.join(root,'before'),audit=JSON.parse(fs.readFileSync(path.join(dir,'audit.json'),'utf8'));
 const file=JSON.parse(fs.readFileSync(path.join(dir,'preview-result.json'),'utf8')).exports.html.saved_path;
 const browser=await chromium.launch({channel:'msedge',headless:true}),page=await browser.newPage({viewport:{width:1280,height:720}}),changes=[];
 try{
  await page.goto(pathToFileURL(file).href,{timeout:120000});await page.waitForFunction(()=>!!window.courseware);
  for(const record of audit.records.filter(r=>!r.passed)){
   await page.evaluate(id=>courseware.goTo(id,false),record.id);await page.evaluate(()=>courseware.inspectLayout());
   const change=await page.evaluate(async()=>{
    const slide=document.querySelector('.slide.active'),initial=await courseware.inspectLayout(),placements=[];
    if(initial.issues.some(i=>i.reason==='body_outside_safe_area')){
     for(const cell of slide.querySelectorAll('.qtext table td,.qtext table th'))cell.style.padding='4px 16px';
    }
    const moving=new Set(initial.issues.map(i=>i.figure).filter(Boolean));
    for(const g of slide.querySelectorAll('.figure-group')){
     if(!moving.has(g.dataset.figureId))continue;
     const geo=MathBankLayout.geometry(slide),obstacles=[...geo.obstacles,...geo.controls,...[...slide.querySelectorAll('.figure-group')].filter(x=>x!==g).map(geo.rect)];
     const before=geo.rect(g),original=g.offsetWidth,preferred=parseFloat(g.style.left),image=g.querySelector('img');
     let found=null;
     // Keep the readable size if another safe position exists. Search at most to
     // the recommended 360px whole-image longest side, never crop or distort.
     const minWidth=Math.min(original,20+280*image.naturalWidth/Math.max(image.naturalWidth,image.naturalHeight));
     for(let width=original;width>=minWidth-.1;width=Math.max(minWidth,width-12)){
      g.style.width=width+'px';
      found=MathBankLayout.candidate(g.offsetWidth,g.offsetHeight,preferred,108,86,1514,obstacles,18);
      if(found){g.style.left=found.left+'px';g.style.top=found.top+'px';break;}
      if(width===minWidth)break;
     }
     if(!found)throw new Error('No readable safe placement '+g.dataset.figureId);
     // Confirmed placement must become the reset baseline, rather than a new
     // automatic seed which could move again on export or reopening.
     for(const a of [...g.attributes])if(a.name.startsWith('data-auto-'))g.removeAttribute(a.name);
     g.removeAttribute('data-layout-overflow');g.dataset.layoutRevision='html-reviewed-20261027-v1';
     placements.push({id:g.dataset.figureId,before,placement:{x:parseFloat(g.style.left),y:parseFloat(g.style.top),width:parseFloat(g.style.width)},imageLongest:Math.max(image.getBoundingClientRect().width,image.getBoundingClientRect().height)/(slide.getBoundingClientRect().width/1600)});
    }
    const checked=await courseware.inspectLayout();
    return {page:slide.dataset.sourcePageId||slide.id,id:slide.id,placements,html:slide.querySelector('.qtext')?.outerHTML,tableAdjusted:initial.issues.some(i=>i.reason==='body_outside_safe_area'),checked};
   });
   changes.push(change);await page.screenshot({path:path.join(root,'repair-'+record.index+'.jpg'),type:'jpeg',quality:90});
   console.log(record.index,record.id,change.checked.passed,change.placements.map(f=>f.placement));
  }
  fs.writeFileSync(path.join(root,'repairs.json'),JSON.stringify(changes,null,2));
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
