(()=>{'use strict';
const DATA=JSON.parse(document.getElementById('course-data').textContent),W=1600,H=900;
const deck=document.getElementById('deck'),slides=Array.from(deck.querySelectorAll(':scope > .slide')),byId=new Map(slides.map(s=>[s.id,s]));
const board=document.getElementById('board'),ctx=board.getContext('2d'),penToggle=document.getElementById('penToggle');
let current=DATA.root,scale=1,penOn=false,mode='pen',ink='#111111',drawing=false,activeStroke=null,activePointerId=null,activePointerType='';
let strokes=[],figureDragging=false,suppressClickUntil=0,wheelLock=0,localAvailable=true;
const strokeMemory=Object.create(null),prefix='touch-math:'+DATA.id+':';
// Original images are embedded in the document. Persist references, not repeated base64.
const figureAssets={get(id){return packedAssetURL(PACK.instances[id])}},figureAssetKeys=new Map();
// Explicit revisions reset only changed originals once; preserve ink and other edits.
const figureLayoutTemplates=new Map();


let portable={};try{portable=JSON.parse(document.getElementById('portable-state').textContent)}catch(_){}
function notice(message){const n=document.getElementById('notice');n.textContent=message;n.style.display='block';setTimeout(()=>n.style.display='none',6000)}
function readLocal(key){try{return localStorage.getItem(prefix+key)}catch(_){localAvailable=false;return null}}
function writeLocal(key,value){try{localStorage.setItem(prefix+key,value)}catch(_){localAvailable=false;notice('浏览器存储不可用，请点“保存课件”保留本次修改。')}}
function fit(){scale=Math.min((innerWidth-138)/W,(innerHeight-24)/H);scale=Math.max(.1,scale);deck.style.transform=`translate3d(-50%,-50%,0) scale(${scale})`;deck.style.setProperty('--touch-size',Math.max(46,Math.ceil(44/scale))+'px');if(byId.has(current)){positionAutomaticFigures(true);fitModeHint()}}
function clamp(v,a,b){return Math.max(a,Math.min(b,v))}
function deselectFigures(){deck.querySelectorAll('.figure-group.selected').forEach(g=>g.classList.remove('selected'))}
function activeSlide(){return byId.get(current)}
function storageKey(id){return 'ink:'+id}
function loadStrokes(id){if(!strokeMemory[id]){let value=readLocal(storageKey(id));try{strokeMemory[id]=value===null?(portable.ink?.[id]||[]):JSON.parse(value)}catch(_){strokeMemory[id]=[]}}strokes=strokeMemory[id];redraw()}
function saveStrokes(){strokeMemory[current]=strokes;writeLocal(storageKey(current),JSON.stringify(strokes))}
function drawStroke(s){if(!s?.points?.length)return;ctx.save();ctx.globalCompositeOperation=s.eraser?'destination-out':'source-over';ctx.strokeStyle=s.color;ctx.lineWidth=s.width;ctx.beginPath();ctx.moveTo(s.points[0].x,s.points[0].y);if(s.points.length===1)ctx.lineTo(s.points[0].x+.01,s.points[0].y+.01);else s.points.slice(1).forEach(p=>ctx.lineTo(p.x,p.y));ctx.stroke();ctx.restore()}
function drawSegment(s,a,b){ctx.save();ctx.globalCompositeOperation=s.eraser?'destination-out':'source-over';ctx.strokeStyle=s.color;ctx.lineWidth=s.width;ctx.beginPath();ctx.moveTo(a.x,a.y);ctx.lineTo(b.x,b.y);ctx.stroke();ctx.restore()}
function redraw(){ctx.clearRect(0,0,W,H);strokes.forEach(drawStroke)}
function clientPoint(x,y){const r=board.getBoundingClientRect();return {x:clamp((x-r.left)/scale,0,W),y:clamp((y-r.top)/scale,0,H)}}
function eventPoint(e){return clientPoint(e.clientX,e.clientY)}
function appendDrawPoint(p){if(!activeStroke||!Number.isFinite(p.x)||!Number.isFinite(p.y))return;const pts=activeStroke.points,last=pts[pts.length-1];if(last&&Math.hypot(p.x-last.x,p.y-last.y)<.28)return;pts.push(p);if(last)drawSegment(activeStroke,last,p);else drawStroke(activeStroke)}
function finishActiveStrokeBeforeNav(){if(drawing)commitInk();inkOwner='';inkTouchId=null}
function serializeFigures(id,compact=false){flushFigureMotions();return Array.from(byId.get(id).querySelectorAll('.figure-group')).map(g=>{const c=g.cloneNode(true);c.classList.remove('selected','dragging');c.removeAttribute('data-bound');if(compact)c.querySelectorAll('img').forEach(im=>{const key=figureAssetKeys.get(im.getAttribute('src'));if(key){im.dataset.courseAsset=key;im.removeAttribute('src')}});return c.outerHTML})}
function saveFigures(){if(!byId.has(current))return;const value=serializeFigures(current,true);packedFigureStates.set(current,value);writeLocal('figures:'+current,JSON.stringify(value))}
function updateNav(){const m=DATA.pages[current];document.getElementById('parentBtn').disabled=!m.parent;document.getElementById('rootBtn').disabled=current===DATA.root;document.getElementById('prevBtn').disabled=!m.prev;document.getElementById('nextBtn').disabled=!m.next;const counter=document.getElementById('pageCounter');counter.textContent=m.kind==='question'?m.counter:'';counter.hidden=m.kind!=='question';deselectFigures()}
// Only newly grouped editable options adapt; original classroom layouts stay intact.
function fitEditableOptions(){
 for(const group of activeSlide().querySelectorAll('.auto-options')){
  const choices=[...group.children],gap=parseFloat(getComputedStyle(group).columnGap)||28;
  const widths=choices.map(choice=>{
   const previous=choice.getAttribute('style');
   choice.style.width='max-content';choice.style.whiteSpace='nowrap';
   const width=choice.offsetWidth;
   if(previous===null)choice.removeAttribute('style');else choice.setAttribute('style',previous);
   choice.style.margin='0';return width;
  });
  const widest=Math.max(0,...widths),available=group.clientWidth;
  const columns=[4,2,1].find(n=>widest<=(available-gap*(n-1))/n)||1;
  group.style.gridTemplateColumns=`repeat(${columns},minmax(0,1fr))`;
  group.style.alignItems='baseline';
 }
}
// Layout diagnostics and automatic placement use the same measured geometry.
function positionAutomaticFigures(reflow=false){MathBankLayout.position(activeSlide(),reflow)}
async function inspectLayout(){
 const id=current;await document.fonts.ready;
 await Promise.all([...activeSlide().querySelectorAll('img')].map(im=>im.decode().catch(()=>null)));
 if(current!==id)throw Error('Page changed during layout check');
 fitEditableOptions();positionAutomaticFigures(true);fitModeHint();
 return MathBankLayout.inspect(activeSlide());
}
function fitModeHint(){
 MathBankLayout.positionCounter(activeSlide());
 const hint=document.getElementById('modeHint'),r=hint.getBoundingClientRect();
 const overlaps=[...activeSlide().querySelectorAll('.figure-group')].some(g=>{const f=g.getBoundingClientRect();return f.left<r.right&&f.right>r.left&&f.top<r.bottom&&f.bottom>r.top});
 hint.style.visibility=overlaps?'hidden':'';
}
function goTo(id,hash=true){if(!DATA.pages[id])return false;finishActiveStrokeBeforeNav();if(byId.has(current))saveFigures();activeSlide()?.classList.remove('active');packedMount(id);current=id;activeSlide().classList.add('active');updateNav();fitEditableOptions();positionAutomaticFigures();fitModeHint();loadStrokes(current);void inspectLayout().catch(()=>{});if(hash)history.replaceState(null,'','#page='+encodeURIComponent(id));packedPrune();return true}
function step(direction){const id=DATA.pages[current][direction];if(id)goTo(id)}
function setInputMode(on){finishActiveStrokeBeforeNav();penOn=on;penToggle.classList.toggle('active',on);document.getElementById('gestureBtn').classList.toggle('active',!on);board.classList.toggle('drawing',on);document.getElementById('modeHint').textContent=on?'板书：单指 / 触控笔连续书写；缩放图片请先点“图片手势”':'图片手势：单指移动 · 双指缩放 · 点击图形显示工具';deselectFigures()}
function copyFigure(g){flushFigureMotion(g);const c=g.cloneNode(true);c.dataset.original='0';c.dataset.bound='';c.dataset.figureId='copy-'+Date.now().toString(36)+'-'+Math.random().toString(36).slice(2,8);c.removeAttribute('id');c.style.left=parseFloat(g.style.left)+24+'px';c.style.top=parseFloat(g.style.top)+24+'px';activeSlide().appendChild(c);initFigure(c);clampFigure(c);deselectFigures();c.classList.add('selected');saveFigures()}
function resetFigures(){flushFigureMotions();activeSlide().querySelectorAll('.figure-group').forEach(g=>{if(g.dataset.original==='1'){restoreFigureBase(g);g.classList.remove('selected')}else{packedDisposeFigure(g);g.remove()}});saveFigures()}
function restoreFigureBase(g){
 g.style.left=g.dataset.baseLeft;g.style.top=g.dataset.baseTop;g.style.width=g.dataset.baseWidth;
 if(g.dataset.baseSlotRatio)g.style.setProperty('--option-slot-ratio',g.dataset.baseSlotRatio);
 else g.style.removeProperty('--option-slot-ratio');
}
function migrateFigureLayout(g){
 const template=figureLayoutTemplates.get(g.dataset.figureId);
 if(g.dataset.original==='1'&&template&&g.dataset.layoutRevision!==template.dataset.layoutRevision){
  // Upgrade untouched legacy option defaults, preserving saved user moves.
  if((template.dataset.autoPosition==='options-row'||[MathBankLayout.policy.revision,'scheme3-option-slot-v2'].includes(template.dataset.layoutRevision))&&['Left','Top','Width'].some(key=>{
   const base=parseFloat(g.dataset['autoLast'+key]??g.dataset['base'+key]);return !Number.isFinite(base)||Math.abs(parseFloat(g.style[key.toLowerCase()])-base)>.1;
  }))return g;
  const replacement=template.cloneNode(true);g.replaceWith(replacement);return replacement;
 }
 return g;
}
function exportHTML(){return packedExportHTML()}

function discardSavedQuestionPanels(slide, records){
 const panel=slide.querySelector('.source-panel');
 if(!panel||!Array.isArray(records))return records;
 const id=panel.dataset.sourcePanelId,src=panel.getAttribute('src');
 return records.filter(markup=>{
  const t=document.createElement('template');t.innerHTML=markup;
  const g=t.content.querySelector('.figure-group'),im=g?.querySelector('img');
  return !(g?.dataset.figureId===id||im?.dataset.courseAsset===id||im?.getAttribute('src')===src);
 });
}

const clockButton=document.getElementById('clockBtn');
let clockTimer;
function updateClock(){
 const now=new Date();
 clockButton.textContent=[now.getHours(),now.getMinutes(),now.getSeconds()].map(n=>String(n).padStart(2,'0')).join(':');
 clockTimer=setTimeout(updateClock,1000-now.getMilliseconds());
}
function showClock(visible){
 clearTimeout(clockTimer);
 clockButton.setAttribute('aria-pressed',String(visible));
 clockButton.classList.toggle('active',visible);
 if(visible)updateClock();else clockButton.textContent='时钟';
}
function initialize(){
 const storedClock=readLocal('clock');
 showClock(storedClock===null?portable.clock===true:storedClock==='true');
 clockButton.onclick=()=>{
  const visible=clockButton.getAttribute('aria-pressed')!=='true';
  showClock(visible);writeLocal('clock',String(visible));
 };
 fit();addEventListener('resize',fit);const dpr=Math.min(2,devicePixelRatio||1);board.width=W*dpr;board.height=H*dpr;ctx.setTransform(dpr,0,0,dpr,0,0);ctx.lineCap='round';ctx.lineJoin='round';
 for(const s of slides)packedRestore(s);
 deck.addEventListener('click',e=>{const b=e.target.closest('[data-jump]');if(b)goTo(b.dataset.jump)});
 document.getElementById('rootBtn').onclick=()=>goTo(DATA.root);document.getElementById('parentBtn').onclick=()=>goTo(DATA.pages[current].parent);
 document.getElementById('prevBtn').onclick=()=>step('prev');document.getElementById('nextBtn').onclick=()=>step('next');
 penToggle.onclick=()=>setInputMode(!penOn);document.getElementById('gestureBtn').onclick=()=>setInputMode(false);
 document.querySelectorAll('[data-color]').forEach(b=>b.onclick=()=>{finishActiveStrokeBeforeNav();ink=b.dataset.color;mode='pen';document.getElementById('eraserBtn').classList.remove('active')});
 document.getElementById('eraserBtn').onclick=()=>{finishActiveStrokeBeforeNav();if(!penOn)setInputMode(true);mode=mode==='eraser'?'pen':'eraser';document.getElementById('eraserBtn').classList.toggle('active',mode==='eraser')};
 document.getElementById('undoBtn').onclick=()=>{finishActiveStrokeBeforeNav();strokes.pop();saveStrokes();redraw()};document.getElementById('clearBtn').onclick=()=>{finishActiveStrokeBeforeNav();strokes=[];saveStrokes();redraw()};
 document.getElementById('resetImagesBtn').onclick=resetFigures;document.getElementById('exportBtn').onclick=exportHTML;
 document.getElementById('fullscreenBtn').onclick=async()=>{try{if(document.fullscreenElement)await document.exitFullscreen();else await document.documentElement.requestFullscreen()}catch(_){notice('可使用浏览器 F11 进入全屏。')}};
 addEventListener('fullscreenchange',()=>{fit();document.getElementById('fullscreenBtn').textContent=document.fullscreenElement?'退出全屏':'全屏'});
 addEventListener('keydown',e=>{if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='s'){e.preventDefault();exportHTML();return}if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='z'){e.preventDefault();document.getElementById('undoBtn').click();return}if(e.repeat)return;if(['ArrowRight','ArrowDown','PageDown',' ','MediaTrackNext'].includes(e.key)){e.preventDefault();step('next')}else if(['ArrowLeft','ArrowUp','PageUp','MediaTrackPrevious'].includes(e.key)){e.preventDefault();step('prev')}else if(e.key==='Home'){e.preventDefault();goTo(DATA.root)}else if(e.key==='Escape'&&!document.fullscreenElement)goTo(DATA.pages[current].parent)});
 addEventListener('wheel',e=>{const g=e.target.closest('.figure-group');if(g&&!penOn){e.preventDefault();resizeFigure(g,parseFloat(g.style.width)*Math.exp(-e.deltaY*.0015));saveFigures();return}if(penOn||drawing||figureDragging||e.ctrlKey||e.altKey||e.shiftKey)return;e.preventDefault();if(performance.now()-wheelLock<450)return;wheelLock=performance.now();step(e.deltaY>0?'next':'prev')},{passive:false});
 document.addEventListener('pointerdown',e=>{if(!e.target.closest('.figure-group')&&!e.target.closest('#toolbar'))deselectFigures()});
 ['pointerup','touchend','touchcancel'].forEach(type=>addEventListener(type,()=>{if(!penOn)saveFigures()},{passive:true}));
 addEventListener('pagehide',()=>{finishActiveStrokeBeforeNav();saveFigures()});
 const hash=new URLSearchParams(location.hash.slice(1)).get('page');setInputMode(false);goTo(Object.hasOwn(DATA.pages,hash)?hash:DATA.root);
 window.courseware={goTo,inspectLayout,get current(){return current},data:DATA,exportHTML,materializeAll:packedMaterializeAll,get packed(){return packedStats()},get mode(){return penOn?'ink':'figures'}};
}

// One live stroke; Touch Events take ownership only if the device actually emits them.
let inkOwner='',inkTouchId=null,lastInkStamp=-1,lastPointerAt=-1e9,lastTouchAt=-1e9;
function consume(e){if(e.cancelable!==false)e.preventDefault();e.stopPropagation();}
function beginInk(x,y,id,type,owner){
  if(drawing)return;
  drawing=true;activePointerId=id;activePointerType=type;inkOwner=owner;lastInkStamp=-1;
  activeStroke={eraser:mode==='eraser',color:ink,width:mode==='eraser'?34:5.2,points:[]};
  appendDrawPoint(clientPoint(x,y));
}
function startDraw(e){
  if(!penOn||inkOwner==='touch'||(e.pointerType!=='touch'&&e.button!==0))return;
  consume(e);lastPointerAt=performance.now();
  if(drawing)return;
  beginInk(e.clientX,e.clientY,e.pointerId,e.pointerType||'mouse','pointer');
  try{board.setPointerCapture(e.pointerId)}catch(_){}
}
function moveDraw(e){
  if(!drawing||inkOwner!=='pointer'||e.pointerId!==activePointerId)return;
  consume(e);lastPointerAt=performance.now();
  let samples=[];try{if(e.getCoalescedEvents)samples=e.getCoalescedEvents()}catch(_){}
  if(!samples||!samples.length)samples=[e];
  for(const sample of samples){
    if(sample.timeStamp<lastInkStamp)continue;
    appendDrawPoint(clientPoint(sample.clientX,sample.clientY));lastInkStamp=sample.timeStamp;
  }
  // Some drivers expose coalescing but omit the newest point from the returned list.
  if(e.timeStamp>=lastInkStamp){appendDrawPoint(eventPoint(e));lastInkStamp=e.timeStamp}
}
function commitInk(){
  if(activeStroke&&activeStroke.points.length){strokes.push(activeStroke);saveStrokes()}
  drawing=false;activeStroke=null;activePointerId=null;activePointerType='';inkOwner='';inkTouchId=null;lastInkStamp=-1;
  redraw();
}
function endDraw(e){
  if(!drawing||inkOwner!=='pointer'||e.pointerId!==activePointerId)return;
  consume(e);if(e.type==='pointerup')appendDrawPoint(eventPoint(e));commitInk();
}
board.addEventListener('pointerdown',startDraw,{passive:false});
window.addEventListener('pointermove',moveDraw,{passive:false,capture:true});
if('onpointerrawupdate' in window)window.addEventListener('pointerrawupdate',moveDraw,{passive:false,capture:true});
window.addEventListener('pointerup',endDraw,{passive:false,capture:true});
window.addEventListener('pointercancel',endDraw,{passive:false,capture:true});
// Capture loss alone is not finger-up: window listeners keep the same stroke alive.
board.addEventListener('lostpointercapture',()=>{},false);
board.addEventListener('touchstart',e=>{
  if(!penOn)return;consume(e);lastTouchAt=performance.now();
  if(inkOwner==='touch'||(drawing&&activePointerType!=='touch'))return;
  const t=e.changedTouches[0];if(!t)return;
  if(!drawing)beginInk(t.clientX,t.clientY,t.identifier,'touch','touch');
  inkOwner='touch';inkTouchId=t.identifier;activePointerId=t.identifier;
},{passive:false});
window.addEventListener('touchmove',e=>{
  if(!penOn||inkOwner!=='touch'||!drawing)return;
  const t=Array.from(e.touches).find(t=>t.identifier===inkTouchId);if(!t)return;
  consume(e);lastTouchAt=performance.now();appendDrawPoint(clientPoint(t.clientX,t.clientY));
},{passive:false,capture:true});
function endInkTouch(e){
  if(inkOwner!=='touch'||!drawing)return;
  const t=Array.from(e.changedTouches).find(t=>t.identifier===inkTouchId);if(!t)return;
  consume(e);if(e.type==='touchend')appendDrawPoint(clientPoint(t.clientX,t.clientY));lastTouchAt=performance.now();commitInk();
}
window.addEventListener('touchend',endInkTouch,{passive:false,capture:true});
window.addEventListener('touchcancel',endInkTouch,{passive:false,capture:true});
// Mouse-only whiteboard drivers and older Chromium paths.
board.addEventListener('mousedown',e=>{
  if(!penOn||e.button!==0||drawing||performance.now()-lastPointerAt<500||performance.now()-lastTouchAt<700)return;
  consume(e);beginInk(e.clientX,e.clientY,1,'mouse','mouse');
},{passive:false});
window.addEventListener('mousemove',e=>{if(!drawing||inkOwner!=='mouse')return;consume(e);appendDrawPoint(eventPoint(e))},{passive:false,capture:true});
window.addEventListener('mouseup',e=>{if(!drawing||inkOwner!=='mouse')return;consume(e);appendDrawPoint(eventPoint(e));commitInk()},{passive:false,capture:true});
window.addEventListener('blur',()=>{if(drawing)commitInk()});
document.addEventListener('visibilitychange',()=>{if(document.hidden&&drawing)commitInk()});
board.addEventListener('dragstart',e=>e.preventDefault());
board.addEventListener('contextmenu',e=>{if(penOn)e.preventDefault()});

// Move an isolated image layer once per frame. Do not invalidate scaled page text
// on every input sample. Commit its final coordinates before saving or reseeding.
const figureMotion=new Map();let figureFrame=0;
function flushFigureMotion(g){
  const pos=figureMotion.get(g);if(!pos)return;
  g.style.left=pos.left+'px';g.style.top=pos.top+'px';
  g.style.removeProperty('transform');g.classList.remove('dragging');figureMotion.delete(g);
}
function flushFigureMotions(){for(const g of figureMotion.keys())flushFigureMotion(g)}
function moveFigureLayer(g,left,top){
  const r=g.getBoundingClientRect(),w=r.width/scale,h=r.height/scale;
  const pixels=scale*(devicePixelRatio||1),snap=v=>Math.round(v*pixels)/pixels;
  figureMotion.set(g,{left:snap(clamp(left,22,Math.max(22,W-w-22))),top:snap(clamp(top,135,Math.max(135,785-h)))});
  g.classList.add('dragging');
  if(!figureFrame)figureFrame=requestAnimationFrame(()=>{
    figureFrame=0;for(const [el,pos] of figureMotion){
      el.style.transform=`translate3d(${pos.left-parseFloat(el.style.left)}px,${pos.top-parseFloat(el.style.top)}px,0)`;
    }
  });
}
// Keep the entire figure within the teaching area, including after a pinch near an edge.
function clampFigure(g){
  flushFigureMotion(g);
  const h=g.getBoundingClientRect().height/scale,w=g.getBoundingClientRect().width/scale;
  g.style.left=clamp(parseFloat(g.style.left)||0,22,Math.max(22,W-w-22))+'px';
  g.style.top=clamp(parseFloat(g.style.top)||0,135,Math.max(135,785-h))+'px';
}
function resizeFigure(g,requested,cx,cy){
  flushFigureMotion(g);
  const oldW=parseFloat(g.style.width),oldH=g.getBoundingClientRect().height/scale;
  const maxW=Math.min(1450,oldW*(640/Math.max(oldH,1)));
  const nw=clamp(requested,140,Math.max(140,maxW));
  const left=parseFloat(g.style.left),top=parseFloat(g.style.top);
  g.style.width=nw+'px';const nh=g.getBoundingClientRect().height/scale;
  g.style.left=(cx===undefined?left-(nw-oldW)/2:cx-nw/2)+'px';
  g.style.top=(cy===undefined?top-(nh-oldH)/2:cy-nh/2)+'px';clampFigure(g);
}
function initFigure(g){
  if(g.dataset.bound)return;g.dataset.bound='1';
  g.dataset.baseLeft=g.dataset.baseLeft||g.style.left;g.dataset.baseTop=g.dataset.baseTop||g.style.top;g.dataset.baseWidth=g.dataset.baseWidth||g.style.width;
  let owner='',points=new Map(),gesture=null,moved=false,lastTouch=-1e9;
  function selected(){deselectFigures();g.classList.add('selected')}
  function seed(){
    flushFigureMotion(g);
    const ps=Array.from(points.values());if(!ps.length){gesture=null;return}
    gesture={left:parseFloat(g.style.left),top:parseFloat(g.style.top),width:parseFloat(g.style.width),height:g.getBoundingClientRect().height/scale,x:ps[0].x,y:ps[0].y};
    if(ps.length>=2){gesture.distance=Math.max(12,Math.hypot(ps[1].x-ps[0].x,ps[1].y-ps[0].y));gesture.mx=(ps[0].x+ps[1].x)/2;gesture.my=(ps[0].y+ps[1].y)/2}
  }
  function move(){
    if(!gesture)return;const ps=Array.from(points.values());
    if(ps.length>=2){
      if(!gesture.distance){seed();return}
      const dist=Math.hypot(ps[1].x-ps[0].x,ps[1].y-ps[0].y),mx=(ps[0].x+ps[1].x)/2,my=(ps[0].y+ps[1].y)/2;
      resizeFigure(g,gesture.width*dist/gesture.distance,gesture.left+gesture.width/2+(mx-gesture.mx)/scale,gesture.top+gesture.height/2+(my-gesture.my)/scale);moved=true;
    }else if(ps.length){const dx=(ps[0].x-gesture.x)/scale,dy=(ps[0].y-gesture.y)/scale;moveFigureLayer(g,gesture.left+dx,gesture.top+dy);if(Math.hypot(dx,dy)>2)moved=true}
  }
  function end(){if(points.size){seed();return}flushFigureMotion(g);owner='';gesture=null;figureDragging=false;g.classList.remove('dragging');if(moved)suppressClickUntil=performance.now()+250;saveFigures()}
  g.addEventListener('pointerdown',e=>{
    if(penOn||e.button!==0||e.target.closest('.fig-tools')||owner==='touch')return;
    e.preventDefault();e.stopPropagation();owner='pointer';points.set(e.pointerId,{x:e.clientX,y:e.clientY});figureDragging=true;moved=false;selected();seed();
    try{g.setPointerCapture(e.pointerId)}catch(_){}
  },{passive:false});
  g.addEventListener('pointermove',e=>{if(owner!=='pointer'||!points.has(e.pointerId))return;e.preventDefault();e.stopPropagation();points.set(e.pointerId,{x:e.clientX,y:e.clientY});move()},{passive:false});
  function endPointer(e){if(owner!=='pointer'||!points.has(e.pointerId))return;e.preventDefault();e.stopPropagation();points.delete(e.pointerId);end()}
  g.addEventListener('pointerup',endPointer,{passive:false});g.addEventListener('pointercancel',endPointer,{passive:false});g.addEventListener('lostpointercapture',endPointer,{passive:false});
  g.addEventListener('touchstart',e=>{
    if(penOn||e.target.closest('.fig-tools'))return;e.preventDefault();e.stopPropagation();lastTouch=performance.now();
    if(owner!=='touch'){points.clear();owner='touch';selected();moved=false}
    for(const t of Array.from(e.targetTouches))points.set(t.identifier,{x:t.clientX,y:t.clientY});figureDragging=true;seed();
  },{passive:false});
  g.addEventListener('touchmove',e=>{if(owner!=='touch')return;e.preventDefault();e.stopPropagation();lastTouch=performance.now();for(const t of Array.from(e.touches))if(points.has(t.identifier))points.set(t.identifier,{x:t.clientX,y:t.clientY});move()},{passive:false});
  function endTouch(e){if(owner!=='touch')return;e.preventDefault();e.stopPropagation();for(const t of Array.from(e.changedTouches))points.delete(t.identifier);lastTouch=performance.now();end()}
  g.addEventListener('touchend',endTouch,{passive:false});g.addEventListener('touchcancel',endTouch,{passive:false});
  if(!window.PointerEvent){
    g.addEventListener('mousedown',e=>{if(penOn||e.button!==0||e.target.closest('.fig-tools')||performance.now()-lastTouch<700)return;e.preventDefault();owner='mouse';points.set(1,{x:e.clientX,y:e.clientY});figureDragging=true;selected();seed()});
    packedTrackWindow(g,'mousemove',e=>{if(owner!=='mouse')return;e.preventDefault();points.set(1,{x:e.clientX,y:e.clientY});move()});
    packedTrackWindow(g,'mouseup',()=>{if(owner==='mouse'){points.clear();end()}});
  }
  g.addEventListener('contextmenu',e=>{e.preventDefault();e.stopPropagation();if(!penOn&&performance.now()-lastTouch>800)copyFigure(g)});
  g.querySelector('.fig-tools').addEventListener('pointerdown',e=>e.stopPropagation());
  g.querySelector('[data-act="copy"]').onclick=e=>{e.stopPropagation();copyFigure(g)};
  g.querySelector('[data-act="reset"]').onclick=e=>{e.stopPropagation();flushFigureMotion(g);restoreFigureBase(g);clampFigure(g);saveFigures()};
  g.querySelector('[data-act="delete"]').onclick=e=>{e.stopPropagation();flushFigureMotion(g);if(g.dataset.original!=='1'){packedDisposeFigure(g);g.remove()}saveFigures()};
}

// Single-file experiment: inert page and asset records, synchronous navigation,
// at most three live slides, and lazy decoding after the file has been parsed.
const PACK=JSON.parse(document.getElementById('pack-data').textContent);
const packedAssetURLs=new Map(),packedPageOrder=new Map(),packedFigureStates=new Map();
const packedWindowHandlers=new WeakMap();
let packedFileReady=document.readyState!=='loading',packedAuditMode=false;
function packedAssetURL(asset){
 if(!asset||!PACK.assets[asset]||!packedFileReady)return '';
 if(packedAssetURLs.has(asset))return packedAssetURLs.get(asset);
 const record=document.getElementById('packed-asset-'+asset);
 if(!record)throw Error('题图资源缺失：'+asset);
 const binary=atob(record.textContent.trim()),bytes=new Uint8Array(binary.length);
 for(let i=0;i<binary.length;i++)bytes[i]=binary.charCodeAt(i);
 const url=URL.createObjectURL(new Blob([bytes],{type:PACK.assets[asset].mime}));
 packedAssetURLs.set(asset,url);
 const canonical=PACK.assets[asset].canonical;
 if(canonical)figureAssetKeys.set(url,canonical);
 return url;
}
function packedImageAsset(im){
 const figure=im.closest('.figure-group');
 // Current originals use their stable instance. Saved copies can contain either
 // the packed asset key or the legacy instance key, even before assets hydrate.
 const keys=[figure?.dataset.original==='1'?PACK.instances[figure.dataset.figureId]:null,
  im.dataset.packAsset,PACK.instances[im.dataset.courseAsset],im.dataset.courseAsset];
 return keys.find(key=>key&&Object.hasOwn(PACK.assets,key));
}
function packedHydrate(slide){
 for(const im of slide.querySelectorAll('img')){
  const asset=packedImageAsset(im);
  if(!asset)continue;
  im.dataset.packAsset=asset;
  const url=packedAssetURL(asset);
  if(url&&im.getAttribute('src')!==url)im.setAttribute('src',url);
  if(url)delete im.dataset.courseAsset;
 }
}
function packedRestore(slide){
 packedHydrate(slide);
 for(const g of slide.querySelectorAll('.figure-group[data-original="1"][data-layout-revision]'))figureLayoutTemplates.set(g.dataset.figureId,g.cloneNode(true));
 let saved,raw=readLocal('figures:'+slide.id);
 try{saved=raw===null?(packedFigureStates.has(slide.id)?packedFigureStates.get(slide.id):portable.figures?.[slide.id]):JSON.parse(raw)}catch(_){}
 saved=discardSavedQuestionPanels(slide,saved);
 if(Array.isArray(saved)){
  // The page supplies the current originals. Saved state can predate an added figure.
  const originals=new Map(Array.from(slide.querySelectorAll('.figure-group[data-original="1"]'),g=>[g.dataset.figureId,g]));
  const seen=new Set(),template=document.createElement('template');
  for(const markup of saved){
   if(typeof markup!=='string')continue;
   template.innerHTML=markup;
   const figure=template.content.firstElementChild;
   if(!figure?.matches('.figure-group'))continue;
   const {figureId,original}=figure.dataset;
   if(!figureId||seen.has(figureId))continue;
   const current=originals.get(figureId);
   if(current&&original==='1')current.replaceWith(figure);
   else if(!current&&original==='0')slide.appendChild(figure);
   else continue;
   seen.add(figureId);
  }
 }
 packedHydrate(slide);
 for(const old of slide.querySelectorAll('.figure-group')){
  const g=migrateFigureLayout(old),im=g.querySelector('img');
  if(im?.dataset.courseAsset&&!packedImageAsset(im)&&!im.getAttribute('src')){g.remove();notice('已跳过缺少原素材的旧图片副本。');continue}
  g.removeAttribute('data-bound');initFigure(g);
 }
}
function packedMarkup(id){
 const record=document.getElementById('packed-page-'+id);
 if(!record)throw Error('题目数据缺失：'+id);
 return JSON.parse(record.textContent);
}
function packedMount(id){
 if(byId.has(id))return byId.get(id);
 const template=document.createElement('template');template.innerHTML=packedMarkup(id);
 const slide=template.content.firstElementChild;
 if(!slide||slide.id!==id||!slide.classList.contains('slide'))throw Error('题目数据无效：'+id);
 slide.classList.remove('active');deck.insertBefore(slide,board);byId.set(id,slide);packedRestore(slide);
 return slide;
}
function packedTrackWindow(g,type,listener){
 const handlers=packedWindowHandlers.get(g)||[];handlers.push([type,listener]);packedWindowHandlers.set(g,handlers);window.addEventListener(type,listener);
}
function packedDisposeFigure(g){
 for(const [type,listener]of packedWindowHandlers.get(g)||[])window.removeEventListener(type,listener);
 packedWindowHandlers.delete(g);figureLayoutTemplates.delete(g.dataset.figureId);figureMotion.delete(g);
}
function packedPrune(){
 if(packedAuditMode)return;
 packedPageOrder.delete(current);packedPageOrder.set(current,true);
 for(const id of byId.keys())if(!packedPageOrder.has(id))packedPageOrder.set(id,true);
 while(packedPageOrder.size>3){
  const id=packedPageOrder.keys().next().value;packedPageOrder.delete(id);
  const slide=byId.get(id);if(!slide||id===current)continue;
  for(const g of slide.querySelectorAll('.figure-group'))packedDisposeFigure(g);
  slide.remove();byId.delete(id);
 }
 const used=new Set();for(const slide of byId.values())for(const im of slide.querySelectorAll('img[data-pack-asset]'))used.add(im.dataset.packAsset);
 for(const [asset,url]of packedAssetURLs)if(!used.has(asset)){URL.revokeObjectURL(url);packedAssetURLs.delete(asset);figureAssetKeys.delete(url)}
}
async function packedMaterializeAll(){
 packedAuditMode=true;
 if(!packedFileReady)await new Promise(resolve=>addEventListener('DOMContentLoaded',resolve,{once:true}));
 for(const id of Object.keys(DATA.pages))packedMount(id);
 for(const slide of byId.values())packedHydrate(slide);
 await Promise.all([...deck.querySelectorAll('img')].map(im=>im.decode().catch(()=>null)));
 return byId.size;
}
function packedStats(){return {fileParsed:packedFileReady,totalPages:Object.keys(DATA.pages).length,mountedPages:byId.size,decodedAssetURLs:packedAssetURLs.size,totalAssets:Object.keys(PACK.assets).length,allPagesForAudit:packedAuditMode}}
addEventListener('DOMContentLoaded',()=>{packedFileReady=true;for(const slide of byId.values())packedHydrate(slide);window.dispatchEvent(new Event('course-assets-ready'))},{once:true});

async function packedExportHTML(){
 if(packedExportHTML.busy)return;packedExportHTML.busy=true;
 const button=document.getElementById('exportBtn');button.disabled=true;
 try{
  if(!packedFileReady)await new Promise(resolve=>addEventListener('DOMContentLoaded',resolve,{once:true}));
  finishActiveStrokeBeforeNav();saveStrokes();saveFigures();
  const saved={ink:{},figures:{},clock:clockButton.getAttribute('aria-pressed')==='true'};
  for(const id of Object.keys(DATA.pages)){
   let raw=readLocal(storageKey(id));
   try{const ink=strokeMemory[id]||(raw===null?portable.ink?.[id]:JSON.parse(raw));if(ink?.length)saved.ink[id]=ink}catch(_){}
   if(byId.has(id)){saved.figures[id]=serializeFigures(id,true);continue}
   raw=readLocal('figures:'+id);
   try{const state=raw===null?(packedFigureStates.has(id)?packedFigureStates.get(id):portable.figures?.[id]):JSON.parse(raw);if(Array.isArray(state))saved.figures[id]=state}catch(_){}
  }
  const parts=[],add=value=>parts.push(new Blob([value],{type:'text/html;charset=utf-8'}));
  const opening=el=>el.cloneNode(false).outerHTML.split('>')[0]+'>';
  add('<!DOCTYPE html>'+opening(document.documentElement)+'<head>');
  for(const node of document.head.children){
   if(!node.matches('meta,title,style,#course-data,#portable-state,#pack-data'))continue;
   const copy=node.cloneNode(true);if(copy.id==='portable-state')copy.textContent=JSON.stringify(saved).replace(/</g,'\\u003c');add(copy.outerHTML);
  }
  add('</head>'+opening(document.body)+opening(document.getElementById('viewport'))+opening(deck));
  const rootTemplate=document.createElement('template');rootTemplate.innerHTML=packedMarkup(DATA.root);rootTemplate.content.firstElementChild.classList.add('active');add(rootTemplate.innerHTML);
  for(const id of ['board','toolbar','modeHint','pageCounter','notice']){
   const copy=document.getElementById(id).cloneNode(true);
   if(id==='board')copy.classList.remove('drawing');if(id==='notice')copy.style.display='none';if(id==='toolbar')copy.querySelector('#exportBtn').disabled=false;add(copy.outerHTML);
  }
  add('</main></div>');for(const id of ['prevBtn','nextBtn'])add(document.getElementById(id).outerHTML);
  add('<div id="packed-pages" hidden>');for(const record of document.querySelectorAll('#packed-pages > script'))add(record.outerHTML);add('</div>');
  add(document.getElementById('course-runtime').outerHTML);
  add('<div id="packed-assets" hidden>');let count=0;
  for(const record of document.querySelectorAll('#packed-assets > script')){add(record.outerHTML);if(++count%20===0)await new Promise(resolve=>setTimeout(resolve,0))}
  add('</div></body></html>');
  const link=document.createElement('a'),url=URL.createObjectURL(new Blob(parts,{type:'text/html;charset=utf-8'}));link.href=url;link.download=DATA.filename.replace(/\.html?$/i,'')+'-已保存.html';link.click();setTimeout(()=>URL.revokeObjectURL(url),30000);
 }catch(error){notice('保存未完成，请重试：'+error.message)}
 finally{button.disabled=false;packedExportHTML.busy=false}
}

async function start(){
 if(document.readyState==='loading')await new Promise(resolve=>document.addEventListener('DOMContentLoaded',resolve,{once:true}));
 if(document.querySelector('#packed-pages').textContent.includes('data-answer-source=')){
  await Promise.all(['35px SimSun','35px "Times New Roman"','italic 35px "Times New Roman"','35px "Cambria Math"'].map(font=>document.fonts.load(font)));
  await document.fonts.load('35px "STIX Two Math"','①');
  await document.fonts.ready;
  paginateClassroomAnswers(deck,DATA);
 }
 initialize();
}
void start();
})();
