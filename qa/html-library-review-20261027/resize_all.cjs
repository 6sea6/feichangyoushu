const fs=require('node:fs'),path=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const root=__dirname,catalog=JSON.parse(fs.readFileSync(path.join(root,'figure-catalog.json'),'utf8'));
 const overrides=fs.existsSync(path.join(root,'panel-overrides.json'))?JSON.parse(fs.readFileSync(path.join(root,'panel-overrides.json'),'utf8')):{};
 for(const r of catalog)r.grid=overrides[r.n]||r.grid||{rows:1,columns:1};
 const specs=Object.fromEntries(catalog.map(r=>[r.id,r]));
 const file=JSON.parse(fs.readFileSync(path.join(root,'before/preview-result.json'),'utf8')).exports.html.saved_path;
 const previous=(process.argv.includes('--failed')||process.argv.includes('--multi'))?JSON.parse(fs.readFileSync(path.join(root,'all-repairs.json'),'utf8')):[];
 const selected=previous.length?new Set(previous.filter(r=>process.argv.includes('--multi')?r.placements.length>1:!r.checked.passed).map(r=>r.id)):null;
 const browser=await chromium.launch({channel:'msedge',headless:true}),page=await browser.newPage({viewport:{width:1280,height:720}}),changes=previous.filter(r=>!selected.has(r.id));
 const out=path.join(root,'all-sized');fs.mkdirSync(path.join(out,'screens'),{recursive:true});
 try{
  await page.goto(pathToFileURL(file).href,{timeout:120000});await page.waitForFunction(()=>!!window.courseware);
  const pages=await page.evaluate(()=>Object.entries(courseware.data.pages).map(([id,p])=>({id,...p})));
  for(const [index,p] of pages.entries()){
   if(p.kind!=='question')continue;
   if(selected&&!selected.has(p.id))continue;
   await page.evaluate(id=>courseware.goTo(id,false),p.id);await page.evaluate(()=>courseware.inspectLayout());
   const change=await page.evaluate(async specs=>{
    const slide=document.querySelector('.slide.active'),initial=await courseware.inspectLayout(),placements=[],groups=[...slide.querySelectorAll('.figure-group')];
    const tableAdjusted=initial.issues.some(i=>i.reason==='body_outside_safe_area');
    if(tableAdjusted)for(const c of slide.querySelectorAll('.qtext table td,.qtext table th'))c.style.padding='4px 16px';
    for(const g of groups){
     const im=g.querySelector('img'),spec=specs[g.dataset.figureId],grid=spec.grid;
     const width=20+360*im.naturalWidth/Math.max(im.naturalWidth/grid.columns,im.naturalHeight/grid.rows);
     g.dataset.reviewTargetWidth=width;g.style.width=width+'px';
    }
    let rowScale=groups.length>1?Math.min(1,(1428-20*(groups.length-1)-20*groups.length)/groups.reduce((sum,g)=>sum+Number(g.dataset.reviewTargetWidth)-20,0)):1;
    let rowLeft=86;
    const occupied=[],geo=MathBankLayout.geometry(slide),obstacles=[...geo.obstacles,...geo.controls];
    let rowTop=350;
    if(groups.length>1){
     const minimumTop=Math.max(108,...geo.obstacles.map(r=>r.bottom+20));
     const bottom=Math.min(882,...geo.controls.map(r=>r.top-20));
     for(let attempt=0;attempt<60;attempt++){
      for(const g of groups)g.style.width=(20+(Number(g.dataset.reviewTargetWidth)-20)*rowScale)+'px';
      const height=Math.max(...groups.map(g=>{const b=geo.rect(g);return b.bottom-b.top}));
      if(height<=bottom-minimumTop){rowTop=Math.max(minimumTop,Math.min(350,bottom-height));break;}
      rowScale*=.99;
     }
    }
    for(const [n,g] of groups.entries()){
     const im=g.querySelector('img'),spec=specs[g.dataset.figureId],target=Number(g.dataset.reviewTargetWidth),oldLeft=parseFloat(g.style.left),oldTop=parseFloat(g.style.top);
     let fitted=null,actual=target;
     // Search the complete target size before any reduction; other images and
     // the page's real text and controls all participate in placement.
     for(let percent=100;percent>=45;percent--){
      actual=20+(target-20)*rowScale*percent/100;g.style.width=actual+'px';
      const preferred=Math.max(86,Math.min(1514-g.offsetWidth,groups.length>1?rowLeft:oldLeft));
      for(const top of groups.length>1?[rowTop]:[Math.max(108,oldTop),108]){
       const exact=geo.rect(g);
       fitted=MathBankLayout.candidate(exact.right-exact.left,exact.bottom-exact.top,preferred,top,86,1514,[...obstacles,...occupied],20);
       if(fitted)break;
      }
      if(fitted)break;
     }
     if(!fitted){g.style.width=target+'px';placements.push({id:g.dataset.figureId,unresolved:true,target,grid:spec.grid});continue;}
     g.style.left=fitted.left+'px';g.style.top=fitted.top+'px';
     for(const a of [...g.attributes])if(a.name.startsWith('data-auto-')||a.name==='data-layout-overflow'||a.name==='data-review-target-width')g.removeAttribute(a.name);
     g.dataset.layoutRevision='html-360-panels-20261027-v2';
     occupied.push(geo.rect(g));
     rowLeft+=actual+20;
     placements.push({id:g.dataset.figureId,grid:spec.grid,targetWidth:target,scale:(actual-20)/(target-20),placement:{x:parseFloat(g.style.left),y:parseFloat(g.style.top),width:actual},imageLongest:360*Math.max(spec.grid.rows,spec.grid.columns)*(actual-20)/(target-20)});
    }
    const checked=await courseware.inspectLayout();
    return {page:slide.dataset.sourcePageId||slide.id,id:slide.id,placements,tableAdjusted,checked};
   },specs);
   if(change.placements.length||change.tableAdjusted){changes.push(change);await page.screenshot({path:path.join(out,'screens',`${index}.jpg`),type:'jpeg',quality:85});}
   if(index%100===0){console.log(index,'/',pages.length,'pages with figures',changes.length,'unresolved',changes.filter(r=>!r.checked.passed).length);fs.writeFileSync(path.join(root,'all-repairs.json'),JSON.stringify(changes));}
  }
  fs.writeFileSync(path.join(root,'all-repairs.json'),JSON.stringify(changes,null,2));
  console.log('DONE',changes.length,'failures',changes.filter(r=>!r.checked.passed).map(r=>r.id));
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
