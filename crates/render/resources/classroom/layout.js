// Shared geometry for placement, the native maker check and the skill audit.
(function(root){'use strict';
 const W=1600,H=900,EPS=.75;
 const overlaps=(a,b,gap=0)=>a.left<b.right+gap-EPS&&a.right>b.left-gap+EPS&&a.top<b.bottom+gap-EPS&&a.bottom>b.top-gap+EPS;
 function geometry(slide){
  const origin=slide.getBoundingClientRect(),unit=origin.width/W;
  const rect=el=>{const r=el.getBoundingClientRect();return {left:(r.left-origin.left)/unit,right:(r.right-origin.left)/unit,top:(r.top-origin.top)/unit,bottom:(r.bottom-origin.top)/unit}};
  const text=slide.querySelector('.qtext'),obstacles=[];
  const remember=r=>{if(r.width&&r.height)obstacles.push({left:(r.left-origin.left)/unit,right:(r.right-origin.left)/unit,top:(r.top-origin.top)/unit,bottom:(r.bottom-origin.top)/unit})};
  if(text){const walker=document.createTreeWalker(text,NodeFilter.SHOW_TEXT);let node;
   while(node=walker.nextNode()){if(!node.textContent.trim()||node.parentElement.closest('math,svg,.figure-group,script,style'))continue;const range=document.createRange();range.selectNodeContents(node);for(const r of range.getClientRects())remember(r);}
   text.querySelectorAll('math,svg,img,.blank,table').forEach(el=>{if(!el.closest('.figure-group')&&!el.parentElement.closest('math,svg'))remember(el.getBoundingClientRect());});
  }
  const controls=[...document.querySelectorAll('#toolbar,#pageCounter,.slide.active .back-link,.slide.active .page-links')]
   .filter(el=>!el.hidden&&getComputedStyle(el).visibility!=='hidden'&&el.getBoundingClientRect().width).map(rect);
  return {rect,obstacles,controls};
 }
 function candidate(width,height,left,top,minimumLeft,right,obstacles,gap,bottom=H-gap+EPS){
  if(right-width<minimumLeft-EPS)return null;
  const maxLeft=Math.max(minimumLeft,right-width);
  const xs=[left,maxLeft,minimumLeft,...obstacles.flatMap(r=>[r.right+gap,r.left-gap-width])]
   .filter(x=>x>=minimumLeft-EPS&&x<=maxLeft+EPS).map(x=>Math.max(minimumLeft,Math.min(maxLeft,x)));
  const ys=[top,...obstacles.map(r=>r.bottom+gap)].filter(y=>y>=top-EPS&&y+height<=bottom);
  const choices=[];for(const x of new Set(xs)){for(const y of new Set(ys)){
   const box={left:x,right:x+width,top:y,bottom:y+height};if(!obstacles.some(r=>overlaps(box,r,gap)))choices.push(box);
  }}
  choices.sort((a,b)=>a.top-b.top||Math.abs(a.left-left)-Math.abs(b.left-left)||b.left-a.left);
  return choices[0]||null;
 }
 function fitLowerRight(g,rect,occupied,bottom){
  const style=getComputedStyle(g),padding=['paddingLeft','paddingRight','borderLeftWidth','borderRightWidth'].reduce((v,k)=>v+(parseFloat(style[k])||0),0);
  const original=Number(g.dataset.autoWidth)||g.offsetWidth,minimum=Number(g.dataset.autoMinScale??1),gap=Number(g.dataset.textGap??18);
  let fitted=null,ratio=1;
  for(let step=0;step<=Math.round((1-minimum)*100);step++){
   ratio=1-step/100;g.style.width=(padding+(original-padding)*ratio)+'px';
   const box=rect(g),width=box.right-box.left,height=box.bottom-box.top;
   const right=Number(g.dataset.autoRight??1514);
   const preferred=Math.min(Number(g.dataset.autoLeft??parseFloat(g.style.left)),right-width);
   fitted=candidate(width,height,preferred,Number(g.dataset.autoTop??350),Number(g.dataset.autoMinLeft??86),right,occupied,gap,bottom);
   if(fitted)break;
  }
  return {fitted,ratio};
 }
 const compactTextClass='auto-compact-figure-text';
 function position(slide,reflow=false,trial=false){
  const lowerRight=[...slide.querySelectorAll('[data-auto-position="lower-right"]')];
  const moved=g=>g.dataset.autoPositioned&&(!reflow||['Left','Top','Width'].some(key=>Math.abs(parseFloat(g.style[key.toLowerCase()])-Number(g.dataset['autoLast'+key]))>.1));
  const fixedFigures=[...slide.querySelectorAll('.figure-group:not([data-auto-position])')];
  const options=[...slide.querySelectorAll('[data-auto-position="options-row"]')],row=[];
  const automaticGroup=lowerRight.length&&lowerRight.every(g=>g.dataset.original==='1'&&!moved(g))&&!fixedFigures.length&&!options.length;
  if(!trial){
   // Recheck normal spacing when available space changes. Keep user-moved or
   // fixed layouts intact, including their previously saved caption spacing.
   if(automaticGroup)for(const g of lowerRight){delete g.dataset.autoCompactText;delete g.dataset.autoCaptionGap;}
   slide.classList.toggle(compactTextClass,lowerRight.some(g=>g.dataset.original==='1'&&g.dataset.autoCompactText==='1'));
  }
  const {rect,obstacles,controls}=geometry(slide),fixed=fixedFigures.map(rect);
  const occupied=[...obstacles,...controls,...fixed];
  const remember=g=>{for(const key of ['Left','Top','Width']){g.dataset['base'+key]=g.style[key.toLowerCase()];g.dataset['autoLast'+key]=parseFloat(g.style[key.toLowerCase()]);}g.dataset.autoPositioned='1';occupied.push(rect(g));};
  for(const g of options){if(moved(g))occupied.push(rect(g));else row.push(g);}
  if(row.length){
   // Keep image options in one row below the complete measured stem, without
   // changing image sizes or explicit/manual placements.
   const gap=Math.max(...row.map(g=>Number(g.dataset.textGap??18))),boxes=row.map(rect);
   const left=Math.min(...boxes.map(r=>r.left)),right=Math.max(...boxes.map(r=>r.right));
   const top=Math.max(...row.map(g=>Number(g.dataset.autoTop??285)),...obstacles.map(r=>r.bottom+gap));
   const fitted=candidate(right-left,Math.max(...boxes.map(r=>r.bottom-r.top)),left,top,left,right,occupied,gap);
   for(const g of row){if(fitted)g.style.top=fitted.top+'px';g.dataset.layoutOverflow=fitted?'0':'1';remember(g);}
  }
  const text=slide.querySelector('.qtext');
  for(const g of lowerRight){
   if(moved(g)){occupied.push(rect(g));continue;}
   const {fitted,ratio}=fitLowerRight(g,rect,occupied);
   if(fitted){g.style.left=fitted.left+'px';g.style.top=fitted.top+'px';}
   // Failure is machine-readable. The published HTML never shows layout warnings.
   g.dataset.autoScale=String(ratio);g.dataset.layoutOverflow=fitted?'0':'1';
   remember(g);
  }
  // Use caption whitespace before changing paragraph rhythm. Every attempt
  // starts from the same complete group and freshly measured text/figure boxes.
  const ordinaryText=text&&[...text.children].every(p=>p.matches('p')&&!p.querySelector('img,svg,table'));
  if(!trial&&automaticGroup&&ordinaryText&&lowerRight.some(g=>g.dataset.layoutOverflow==='1')){
   const snapshots=lowerRight.map(g=>[g,g.getAttribute('style'),{...g.dataset}]);
   const restore=()=>{
    slide.classList.remove(compactTextClass);
    for(const[g,style,data]of snapshots){g.setAttribute('style',style);for(const key of Object.keys(g.dataset))if(!Object.hasOwn(data,key))delete g.dataset[key];Object.assign(g.dataset,data);}
   };
   const attempts=[[6,false],[4,false]];
   if(text.children.length>1)attempts.push([10,true],[6,true],[4,true]);
   for(const[gap,compactText]of attempts){
    restore();
    for(const g of lowerRight){
     const caption=g.querySelector(':scope > .figure-caption');
     if(caption&&parseFloat(getComputedStyle(caption).marginTop)>gap)g.dataset.autoCaptionGap=String(gap);
    }
    slide.classList.toggle(compactTextClass,compactText);position(slide,true,true);
    if(lowerRight.every(g=>g.dataset.layoutOverflow==='0')){
     if(compactText)lowerRight.forEach(g=>g.dataset.autoCompactText='1');
     return;
    }
   }
   restore();
  }
 }
 function positionCounter(slide){
  const counter=document.getElementById('pageCounter');if(!counter||counter.hidden)return;
  // The passive counter yields to reviewed figure geometry, rather than moving
  // or shrinking a manually placed figure just to make room for page numbers.
  for(const key of ['left','top','right','bottom'])counter.style.removeProperty(key);
  const {rect,obstacles}=geometry(slide),box=rect(counter),gap=18;
  const occupied=[...obstacles,...slide.querySelectorAll('.figure-group')].map(r=>r instanceof Element?rect(r):r);
  for(const el of document.querySelectorAll('#toolbar,.slide.active .back-link,.slide.active .page-links'))if(!el.hidden&&el.getBoundingClientRect().width)occupied.push(rect(el));
  if(!occupied.some(r=>overlaps(box,r,gap)))return;
  const fitted=candidate(box.right-box.left,box.bottom-box.top,box.left,box.top,86,1560,occupied,gap,H-gap);
  if(fitted){counter.style.right='auto';counter.style.bottom='auto';counter.style.left=fitted.left+'px';counter.style.top=fitted.top+'px';}
 }
 function inspect(slide){
  const {rect,obstacles,controls}=geometry(slide),issues=[],figures=[...slide.querySelectorAll('.figure-group')];
  const record=(reason,extra={})=>issues.push({reason,...extra});
  const head=slide.querySelector('.slide-head');if(head&&obstacles.some(r=>overlaps(r,rect(head))))record('heading_overlap');
  if(obstacles.some(r=>r.left<-.75||r.right>W+.75||r.top<0||r.bottom>H+.75||controls.some(c=>overlaps(r,c))))record('body_outside_safe_area');
  const boxes=figures.map(g=>({figure:g.dataset.figureId||'',...rect(g),image:g.querySelector('img')?rect(g.querySelector('img')):null}));
  figures.forEach((g,index)=>{const box=boxes[index],gap=Number(g.dataset.textGap??18),im=g.querySelector('img');
   if(im&&(!im.complete||!im.naturalWidth))record('missing_image',{figure:box.figure});
   if(box.left<gap-EPS||box.right>W-gap+EPS||box.top<90-EPS||box.bottom>H-gap+EPS)record('figure_out_of_bounds',{figure:box.figure,box});
   if(obstacles.some(r=>overlaps(box,r)))record('figure_text_overlap',{figure:box.figure,box});
   if(controls.some(r=>overlaps(box,r,gap)))record('figure_control_overlap',{figure:box.figure,box});
   if(g.dataset.layoutOverflow==='1')record('no_safe_automatic_position',{figure:box.figure,box});
   for(let prior=0;prior<index;prior++)if(overlaps(box,boxes[prior],gap))record('figure_overlap',{figure:box.figure,other:boxes[prior].figure});
  });
  return {page:slide.id,question:slide.dataset.questionId||null,source_page:slide.dataset.sourcePageId||null,
   label:slide.querySelector('.slide-title,h1')?.textContent||'',passed:!issues.length,issues,figures:boxes,
   ...(issues.length?{text_rectangles:obstacles,controls}:{})};
 }
 const api={geometry,overlaps,candidate,position,positionCounter,inspect};
 if(typeof module!=='undefined'&&module.exports)module.exports=api;else root.MathBankLayout=api;
})(typeof globalThis==='undefined'?this:globalThis);
