// Shared geometry for placement, the native maker check and the skill audit.
(function(root){'use strict';
 const policy=root.MathBankOptionPolicy||(typeof module!=='undefined'&&require('./option_policy.json'));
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
 function computeOptionSlot(ratios,innerWidth,maxRatio=policy.singleRowMaxRatio){
  const valid=x=>Number.isFinite(x)&&x>0;
  if(!valid(innerWidth)||!valid(maxRatio)||!Array.isArray(ratios)||!ratios.length||!Array.from(ratios).every(valid))return null;
  const t=[...ratios].sort((a,b)=>a-b),n=t.length;
  const median=(t[Math.floor((n-1)/2)]+t[Math.floor(n/2)])/2;
  const upper=Math.max(policy.minRatio,maxRatio);
  const h0=innerWidth/(t[n-1]>policy.spreadThreshold*t[0]?policy.fallbackRatio:Math.min(upper,Math.max(policy.minRatio,median)));
  const floor=policy.longEdgeFloor*innerWidth/Math.max(1,t[0]),height=Math.min(policy.maxSlotHeight,Math.max(h0,floor));
  return {height,slotRatio:innerWidth/height,floorExceeded:floor>policy.maxSlotHeight};
 }
 function physicalRows(groups,rect){
  const rows=[];
  for(const g of groups.sort((a,b)=>rect(a).top-rect(b).top)){
   const last=rows.at(-1);
   if(last&&rect(g).top-rect(last[0]).top<=2)last.push(g);else rows.push([g]);
  }
  return rows;
 }
 function modified(g){
  return g.dataset.original==='0'||['Left','Top','Width'].some(key=>{
   const base=parseFloat(g.dataset['autoLast'+key]??g.dataset['base'+key]);
   return Math.abs(parseFloat(g.style[key.toLowerCase()])-base)>.1;
  });
 }
 function position(slide,reflow=false,trial=false){
  const lowerRight=[...slide.querySelectorAll('[data-auto-position="lower-right"]')];
  const moved=g=>g.dataset.autoPositioned&&(!reflow||['Left','Top','Width'].some(key=>Math.abs(parseFloat(g.style[key.toLowerCase()])-Number(g.dataset['autoLast'+key]))>.1));
  const fixedFigures=[...slide.querySelectorAll('.figure-group:not([data-auto-position])')];
  const options=[...slide.querySelectorAll('[data-auto-position="options-row"]')],pending=[];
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
  // A saved edit must not change the median or base positions of its siblings.
  const userLayout=options.some(g=>g.dataset.original!=='0'&&modified(g));
  for(const g of options){if(userLayout||moved(g)||modified(g))occupied.push(rect(g));else pending.push(g);}
  let nextTop=0;
  for(const row of physicalRows(pending,rect)){
   const sharedGroup=row.length>1&&row[0].dataset.autoScaleGroup&&row.every(g=>g.dataset.autoScaleGroup===row[0].dataset.autoScaleGroup);
   if(sharedGroup){
    for(const g of row){
     const im=g.querySelector('img');
     const r=im?.naturalWidth&&im.naturalHeight?im.naturalWidth/im.naturalHeight:
      Number(im?.getAttribute('width'))/Number(im?.getAttribute('height'));
     if(Number.isFinite(r)&&r>0){
      g.dataset.baseSlotRatio=r.toFixed(6);
      g.style.setProperty('--option-slot-ratio',g.dataset.baseSlotRatio);
     }
    }
   }else{
    const widths=row.map(g=>parseFloat(g.style.width)),width=Math.min(...widths);
    const slot=computeOptionSlot(row.map(g=>{
     const im=g.querySelector('img');
     return im?.naturalWidth&&im.naturalHeight?im.naturalWidth/im.naturalHeight:
      Number(im?.getAttribute('width'))/Number(im?.getAttribute('height'));
    }),width-policy.cardPadding);
    for(const g of row){
     g.style.width=width+'px';
     if(slot){
      g.dataset.baseSlotRatio=slot.slotRatio.toFixed(6);
      g.style.setProperty('--option-slot-ratio',g.dataset.baseSlotRatio);
     }else{
      delete g.dataset.baseSlotRatio;
      g.style.removeProperty('--option-slot-ratio');
     }
    }
   }
   const gap=Math.max(...row.map(g=>Number(g.dataset.textGap??18))),boxes=row.map(rect);
   const left=Math.min(...boxes.map(r=>r.left)),right=Math.max(...boxes.map(r=>r.right));
   const top=Math.max(nextTop,...row.map(g=>Number(g.dataset.autoTop??285)),...obstacles.map(r=>r.bottom+gap));
   const fitAt=y=>candidate(right-left,Math.max(...boxes.map(r=>r.bottom-r.top)),left,y,left,right,occupied,gap);
   const fitted=fitAt(top)||fitAt(Math.max(108,nextTop,...obstacles.map(r=>r.bottom+gap)));
   for(const g of row){g.style.top=(fitted?.top??top)+'px';nextTop=Math.max(nextTop,rect(g).bottom+policy.gapY);g.dataset.layoutOverflow=fitted?'0':'1';remember(g);}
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
 // Project the visible columns of each decoded image into slide coordinates.
 function inkSpan(im,rect){
  if(!im?.naturalWidth||!im.naturalHeight)return null;
  const box=rect(im),w=box.right-box.left,h=box.bottom-box.top;
  const dw=Math.min(w,h*im.naturalWidth/im.naturalHeight),x=box.left+(w-dw)/2;
  const canvas=document.createElement('canvas');
  const k=Math.min(1,1024/Math.max(im.naturalWidth,im.naturalHeight));
  canvas.width=Math.max(1,Math.round(im.naturalWidth*k));
  canvas.height=Math.max(1,Math.round(im.naturalHeight*k));
  try{
   const ctx=canvas.getContext('2d'),a=canvas.width,b=canvas.height;
   ctx.drawImage(im,0,0,a,b);
   const data=ctx.getImageData(0,0,a,b).data;
   let l=a,r=0;
   for(let i=0;i<data.length;i+=4){
    if(data[i+3]*(255-Math.min(data[i],data[i+1],data[i+2]))>2550){
     const u=(i/4)%a;l=Math.min(l,u);r=Math.max(r,u+1);
    }
   }
   if(r>l)return [x+l*dw/a,x+r*dw/a];
  }catch{/* Local cross-origin images can be opaque to canvas. */}
  return null;
 }
 function inspect(slide){
  const warnings=[],inkGaps=[];
  const {rect,obstacles,controls}=geometry(slide),issues=[],figures=[...slide.querySelectorAll('.figure-group')];
  const record=(reason,extra={})=>issues.push({reason,...extra});
  const options=figures.filter(g=>g.classList.contains('option-figure')&&!modified(g)&&g.querySelector('.figure-caption')?.textContent.trim());
  for(const row of physicalRows(options,rect)){
   const spans=row.map(g=>inkSpan(g.querySelector('img'),rect));
   if(spans.every(Boolean)){
    spans.sort((a,b)=>a[0]-b[0]);
    for(let i=1;i<spans.length;i++){
     const gap=spans[i][0]-spans[i-1][1];
     inkGaps.push(gap);
     if(gap<policy.minInkGapPx)warnings.push({reason:'option_ink_gap',gap});
    }
   }
   const ys=row.map(g=>rect(g.querySelector('.figure-caption')).top);
   const delta=Math.max(...ys)-Math.min(...ys);
   if(delta>EPS)record('option_caption_misaligned',{delta,figures:row.map(g=>g.dataset.figureId)});
  }
  const head=slide.querySelector('.slide-head');if(head&&obstacles.some(r=>overlaps(r,rect(head))))record('heading_overlap');
  if(obstacles.some(r=>r.left<-.75||r.right>W+.75||r.top<0||r.bottom>H+.75||controls.some(c=>overlaps(r,c))))record('body_outside_safe_area');
  const cardGrid=slide.querySelector('.card-grid');
  if(cardGrid){
   const gridBox=rect(cardGrid),dirHead=slide.querySelector('.dir-head');
   if(dirHead&&overlaps(gridBox,rect(dirHead)))record('directory_heading_overlap',{box:gridBox});
   if(gridBox.left<-EPS||gridBox.right>W+EPS||gridBox.top<0||gridBox.bottom>713+EPS)record('directory_out_of_bounds',{box:gridBox});
   if(controls.some(c=>overlaps(gridBox,c)))record('directory_control_overlap',{box:gridBox});
   const origin=slide.getBoundingClientRect(),unit=origin.width/W;
   for(const card of cardGrid.querySelectorAll('.card')){
    const cBox=rect(card),raw=card.getBoundingClientRect(),label=card.textContent?.trim()||'';
    if(raw.width<43.9||raw.height<43.9)record('card_touch_target_too_small',{card:label,width:raw.width,height:raw.height});
    if(card.scrollHeight>card.clientHeight+2||card.scrollWidth>card.clientWidth+2)record('card_item_overflow',{card:label});
    const inner={left:cBox.left+1.5,right:cBox.right-1.5,top:cBox.top+1.5,bottom:cBox.bottom-1.5};
    const noEl=card.querySelector('.card-no'),titleEl=card.querySelector('.card-title');
    let noBox=null;
    for(const [part,el] of [['card-no',noEl],['card-title',titleEl]]){
     if(!el)continue;
     if(el.scrollWidth>el.clientWidth+2)record('card_text_outside_button',{card:label,part});
     const range=document.createRange();range.selectNodeContents(el);
     const lineTops=[];let outside=false,overlapNo=false;
     for(const r of range.getClientRects()){
      if(!r.width||!r.height)continue;
      const edge={left:(r.left-origin.left)/unit,right:(r.right-origin.left)/unit,top:(r.top-origin.top)/unit,bottom:(r.bottom-origin.top)/unit};
      if(edge.left<inner.left-EPS||edge.right>inner.right+EPS||edge.top<inner.top-EPS||edge.bottom>inner.bottom+EPS)outside=true;
      if(!lineTops.some(t=>Math.abs(t-edge.top)<=2))lineTops.push(edge.top);
      if(part==='card-no')noBox=noBox?{left:Math.min(noBox.left,edge.left),right:Math.max(noBox.right,edge.right),top:Math.min(noBox.top,edge.top),bottom:Math.max(noBox.bottom,edge.bottom)}:edge;
      else if(noBox&&overlaps(edge,noBox))overlapNo=true;
     }
     if(outside)record('card_text_outside_button',{card:label,part});
     if(part==='card-no'&&lineTops.length>1)record('card_number_wrapped',{card:label,lines:lineTops.length});
     if(overlapNo)record('card_number_title_overlap',{card:label});
    }
   }
  }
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
   label:slide.querySelector('.slide-title,h1')?.textContent||'',passed:!issues.length,issues,warnings,inkGaps,figures:boxes,
   ...(issues.length?{text_rectangles:obstacles,controls}:{})};
 }
 const api={policy,computeOptionSlot,geometry,overlaps,candidate,position,positionCounter,inspect};
 if(typeof module!=='undefined'&&module.exports)module.exports=api;else root.MathBankLayout=api;
})(typeof globalThis==='undefined'?this:globalThis);
