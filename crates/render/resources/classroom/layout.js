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
 function position(slide,reflow=false){
  const lowerRight=[...slide.querySelectorAll('[data-auto-position="lower-right"]')];
  slide.classList.toggle(compactTextClass,lowerRight.some(g=>g.dataset.original==='1'&&g.dataset.autoCompactText==='1'));
  const {rect,obstacles,controls}=geometry(slide),fixed=[...slide.querySelectorAll('.figure-group:not([data-auto-position])')].map(rect);
  const occupied=[...obstacles,...controls,...fixed];
  const moved=g=>g.dataset.autoPositioned&&(!reflow||['Left','Top','Width'].some(key=>Math.abs(parseFloat(g.style[key.toLowerCase()])-Number(g.dataset['autoLast'+key]))>.1));
  const remember=g=>{for(const key of ['Left','Top','Width']){g.dataset['base'+key]=g.style[key.toLowerCase()];g.dataset['autoLast'+key]=parseFloat(g.style[key.toLowerCase()]);}g.dataset.autoPositioned='1';occupied.push(rect(g));};
  const options=[...slide.querySelectorAll('[data-auto-position="options-row"]')],row=[];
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
   const canCompact=lowerRight.length===1&&g.dataset.original==='1'&&!fixed.length&&!options.length
    &&Number(g.dataset.autoMinScale)<1&&text?.children.length>1
    &&[...text.children].every(p=>p.matches('p')&&!p.querySelector('img,svg,table'));
   let {fitted,ratio}=fitLowerRight(g,rect,occupied,canCompact?785:undefined);
   if(canCompact&&!fitted){
    // Recover room for a single composite without reducing the font or the image scale floor.
    const wasCompact=slide.classList.contains(compactTextClass);
    slide.classList.add(compactTextClass);
    const compactGeometry=geometry(slide);
    ({fitted,ratio}=fitLowerRight(g,rect,[...compactGeometry.obstacles,...controls],785));
    if(fitted)g.dataset.autoCompactText='1';
    else{
     slide.classList.toggle(compactTextClass,wasCompact);
     ({fitted,ratio}=fitLowerRight(g,rect,occupied));
    }
   }
   if(fitted){g.style.left=fitted.left+'px';g.style.top=fitted.top+'px';}
   // Failure is machine-readable. The published HTML never shows layout warnings.
   g.dataset.autoScale=String(ratio);g.dataset.layoutOverflow=fitted?'0':'1';
   remember(g);
  }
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
 const api={geometry,overlaps,candidate,position,inspect};
 if(typeof module!=='undefined'&&module.exports)module.exports=api;else root.MathBankLayout=api;
})(typeof globalThis==='undefined'?this:globalThis);
