const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const root=__dirname,file=JSON.parse(fs.readFileSync(path.join(root,'base/preview-result.json'))).exports.html.saved_path;
 const browser=await chromium.launch({channel:'msedge',headless:true}),results={};
 try{for(const style of [1,2,3]){
  const context=await browser.newContext({viewport:{width:1280,height:720}}),p=await context.newPage();await p.goto(pathToFileURL(file).href);await p.waitForFunction(()=>!!window.courseware);
  const ids=await p.evaluate(()=>Object.keys(courseware.data.pages).filter(id=>courseware.data.pages[id].kind==='question'));results[style]=[];
  for(const id of ids){await p.evaluate(id=>courseware.goTo(id,false),id);await p.evaluate(()=>courseware.inspectLayout());
   const record=await p.evaluate(async style=>{
    const slide=document.querySelector('.slide.active'),text=slide.querySelector('.qtext'),figure=slide.querySelector('.figure-group'),image=figure.querySelector('img');
    const oldText=text.textContent,originalWidth=parseFloat(figure.style.width),target=slide.dataset.sourcePageId==='q1-p1'?740:20+360*image.naturalWidth/Math.max(image.naturalWidth,image.naturalHeight);
    const width=style===2?Math.min(target,620):target;
    figure.style.width=width+'px';const right=1514,gap=40,left=right-width,textWidth=left-gap-86;
    text.style.width=(style===2?textWidth:1428)+'px';
    let tail=null;
    if(style===3){
     const children=[...text.children];let split=children.findIndex(el=>el.matches('.options,.subitems')||/^[（(]\s*1\s*[）)]/.test(el.textContent.trim()));
     // Keep introductory reading material above the subquestion and its options.
     if(split<0&&children.length>1){const i=children.findIndex((el,i)=>i>0&&/^(求证|试判断|判断|若|探究)/.test(el.textContent.trim()));if(i>0)split=i;}
     if(split>=0){tail=document.createElement('div');tail.className='layout-preview-details';tail.style.width=textWidth+'px';children[split].before(tail);for(const el of children.slice(split))tail.append(el);}
    }
    await document.fonts.ready;
    const geo=MathBankLayout.geometry(slide);let top=108;
    if(style===1){
     // Right/bottom is an explicit sample layout, constrained by all real text
     // and classroom controls. Shrink only when that anchor has no safe space.
     const bottom=Math.min(780,...geo.controls.filter(r=>r.right>right-target-20&&r.left<right+20).map(r=>r.top-22));let found=false;
     for(let percent=100;percent>=45;percent--){figure.style.width=(20+(target-20)*percent/100)+'px';const box=geo.rect(figure),w=box.right-box.left,h=box.bottom-box.top;
      const candidate={left:right-w,right,top:bottom-h,bottom};
      if(candidate.top>=108&&![...geo.obstacles,...geo.controls].some(o=>MathBankLayout.overlaps(candidate,o,20))){figure.style.left=candidate.left+'px';figure.style.top=candidate.top+'px';found=true;break;}
     }
     if(!found)throw Error('No safe lower-right placement: '+slide.id);
    }else{
     if(style===3)top=tail?geo.rect(tail).top:Math.max(108,...geo.obstacles.map(b=>b.bottom+24));
     // Use available vertical space while retaining the chosen alignment.
     const bottom=Math.min(780,...geo.controls.filter(r=>r.right>left-20&&r.left<right+20).map(r=>r.top-22));
     for(let percent=100;percent>=40;percent--){
      figure.style.width=(20+(width-20)*percent/100)+'px';
      if(geo.rect(figure).bottom-geo.rect(figure).top<=bottom-top)break;
     }
     const actualWidth=parseFloat(figure.style.width);figure.style.left=(right-actualWidth)+'px';figure.style.top=top+'px';
    }
    for(const a of [...figure.attributes])if(a.name.startsWith('data-auto-')||a.name==='data-layout-overflow')figure.removeAttribute(a.name);
    figure.dataset.layoutRevision='three-style-preview-'+style;
    const assertText=text.textContent===oldText;
    const checked=await courseware.inspectLayout();
    return {id:slide.id,page:slide.dataset.sourcePageId,qtext:text.outerHTML,placement:{x:parseFloat(figure.style.left),y:parseFloat(figure.style.top),width:parseFloat(figure.style.width)},figure:figure.dataset.figureId,checked,textPreserved:assertText};
   },style);
   assert(record.textPreserved);results[style].push(record);
   fs.mkdirSync(path.join(root,'draft',String(style)),{recursive:true});await p.screenshot({path:path.join(root,'draft',String(style),id+'.jpg'),type:'jpeg',quality:85});
  }
  await context.close();
 }}finally{await browser.close()}
 fs.writeFileSync(path.join(root,'layouts.json'),JSON.stringify(results,null,2));console.log(Object.fromEntries(Object.entries(results).map(([k,v])=>[k,v.filter(r=>!r.checked.passed).map(r=>({id:r.id,issues:r.checked.issues}))])));
})().catch(e=>{console.error(e);process.exitCode=1});
