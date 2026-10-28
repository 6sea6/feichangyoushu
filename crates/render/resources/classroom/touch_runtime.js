/* Offline classroom runtime. Ink and figure transforms use stable page IDs. */
(async () => {
  'use strict';
  const $ = id => document.getElementById(id);
  function fitOptions(root) {
    root.querySelectorAll('.options').forEach(group => {
      // Image options retain their existing arrangement and gestures.
      if (group.children.length !== 4 || group.querySelector('img,.figure-group')) return;
      const widest = Math.max(...Array.from(group.children, option => {
        const saved = option.style.cssText;
        Object.assign(option.style, {position:'absolute',visibility:'hidden',width:'max-content',maxWidth:'none',whiteSpace:'nowrap'});
        const width = option.offsetWidth;
        option.style.cssText = saved;
        return width;
      }));
      const gap = parseFloat(getComputedStyle(group).columnGap);
      const columns = [4,2,1].find(count => widest * count + gap * (count - 1) <= group.clientWidth) || 1;
      group.style.gridTemplateColumns = `repeat(${columns},minmax(0,1fr))`;
    });
  }
  let pages = JSON.parse($('course-data').textContent);
  // Preserve every source block and create continuation pages whenever the
  // 1600×900 stage cannot contain it. Measurement happens in design pixels.
  const measure = document.createElement('article');
  measure.className = 'content';
  Object.assign(measure.style, {position: 'fixed', left: '-20000px', top: '0', height: 'auto', overflow: 'visible', visibility: 'hidden'});
  document.body.appendChild(measure);
  const expanded = [];
  for (const page of pages) {
    // Saved files contain the measured pages already. Do not paginate them a
    // second time: page and original-image IDs are the annotation keys.
    if (page.layoutVersion === 2) { expanded.push(page); continue; }
    const holder = document.createElement('div'); holder.innerHTML = page.html;
    const sourceHead = holder.querySelector('.slide-head');
    sourceHead?.remove();
    holder.querySelectorAll('.lesson-label,.source-note').forEach(node => node.remove());
    if (Array.isArray(page.sourceLayout)) {
      // These pages already have the original authored layout and continuation
      // boundaries. Reuse them instead of reconstructing their question text.
      expanded.push({...page, html: holder.innerHTML, layoutVersion: 2});
      continue;
    }
    // Imported page classes identify figures without inspecting or rewriting
    // any question text. Keep graphic choices together and restore the
    // reference's left-text/right-diagram arrangement for standalone figures.
    const children = Array.from(holder.childNodes).filter(node => node.nodeType !== Node.TEXT_NODE || node.textContent.trim());
    for (let start = 0; start < children.length;) {
      let end = start;
      while (end < children.length && children[end].matches?.('.option-figure')) end++;
      if (end - start === 4) {
        const group = document.createElement('div'); group.className = 'options graphic-options';
        children[start].before(group); children.slice(start, end).forEach(figure => group.appendChild(figure));
      }
      start = end > start ? end : start + 1;
    }
    if (!holder.querySelector('.option-figure')) {
      const figures = Array.from(holder.children).filter(node => node.matches('.figure-group'));
      const text = Array.from(holder.children).find(node => node.matches('.qtext'));
      if (figures.length === 1 && text && text.nextElementSibling === figures[0]) {
        const body = document.createElement('div'); body.className = 'question-body with-figure';
        text.before(body); body.append(text, figures[0]);
      }
    }
    await Promise.all(Array.from(holder.querySelectorAll('img')).map(image => image.decode ? image.decode().catch(() => {}) : Promise.resolve()));
    const sideBySide = holder.querySelector('.with-figure');
    if (sideBySide) {
      measure.innerHTML = sideBySide.outerHTML; fitOptions(measure);
      await Promise.all(Array.from(measure.querySelectorAll('img')).map(image => image.decode ? image.decode().catch(() => {}) : Promise.resolve()));
      if (measure.scrollHeight > 900) {
        // A narrow text column must never force smaller type or clipping.
        // Return the original text/figure order to ordinary pagination.
        sideBySide.before(...Array.from(sideBySide.children)); sideBySide.remove();
      }
    }
    const blocks = [];
    function unpack(node) {
      if (node.nodeType === Node.TEXT_NODE && !node.textContent.trim()) return;
      if (node.nodeType === Node.ELEMENT_NODE && ['DIV', 'SECTION', 'ARTICLE'].includes(node.tagName) && !node.matches('.options,.figure-group,.slide-head,.math-item,.question-body')) {
        Array.from(node.childNodes).forEach(unpack);
      } else blocks.push(node);
    }
    Array.from(holder.childNodes).forEach(unpack);
    let fragments = [], chunk = [];
    const measureChunk = () => { measure.innerHTML = chunk.map(node => node.outerHTML || node.textContent).join(''); fitOptions(measure); return measure.scrollHeight; };
    for (const block of blocks) {
      chunk.push(block);
      if (measureChunk() > 900 && chunk.length > 1) {
        chunk.pop(); fragments.push(chunk); chunk = [block]; measureChunk();
      }
      // A text paragraph may contain several independently complete sentences.
      // Preserve inline math/images as units when splitting a very tall block.
      if (measure.scrollHeight > 900 && block.nodeType === Node.ELEMENT_NODE && !block.querySelector('img') && block.tagName !== 'TABLE' && block.childNodes.length > 1) {
        chunk.pop(); if (chunk.length) fragments.push(chunk); chunk = [];
        let piece = block.cloneNode(false);
        for (const child of Array.from(block.childNodes)) {
          piece.appendChild(child.cloneNode(true)); chunk = [piece];
          if (measureChunk() > 900 && piece.childNodes.length > 1) {
            piece.removeChild(piece.lastChild); fragments.push([piece]);
            piece = block.cloneNode(false); piece.appendChild(child.cloneNode(true)); chunk = [piece];
          }
        }
      }
    }
    if (chunk.length || !fragments.length) fragments.push(chunk);
    fragments.forEach((fragment, i) => expanded.push({...page,
      layoutVersion: 2,
      id: fragments.length === 1 ? page.id : page.id + '-part-' + (i + 1),
      label: page.label + (fragments.length > 1 ? ' · 分页 ' + (i + 1) + '/' + fragments.length : ''),
      html: fragment.map(node => node.outerHTML || node.textContent).join(''),
      answerSpace: i === fragments.length - 1 ? page.answerSpace : 0}));
  }
  measure.remove(); pages = expanded;
  const signature = pages.map(p => p.id).join('|');
  let hash = 2166136261;
  for (let i = 0; i < signature.length; i++) hash = Math.imul(hash ^ signature.charCodeAt(i), 16777619);
  // Issued once by the exporter; saved HTML retains this same node and ID.
  const exportId = JSON.parse($('export-id').textContent);
  const storageKey = 'math-classroom-v1-' + exportId + '-' + (hash >>> 0);
  const freshState = () => ({version: 1, updatedAt: 0, page: 0, pages: {}});
  let state = freshState();
  try {
    const embedded = JSON.parse($('saved-state').textContent);
    const local = JSON.parse(localStorage.getItem(storageKey) || '{}');
    // A transferred file restores its embedded ink. On later visits, newer
    // local changes (including an intentional clear) take precedence.
    if (embedded.version === 1 && local.version === 1) {
      state = Number(local.updatedAt || 0) > Number(embedded.updatedAt || 0) ? local : embedded;
    } else if (embedded.version === 1) state = embedded;
    else if (local.version === 1) state = local;
  } catch (_) { /* file:// or privacy settings can disable local storage */ }
  if (!state.pages || typeof state.pages !== 'object') state = freshState();
  let index = Math.max(0, Math.min(pages.length - 1, Number(state.page) || 0));
  let mode = 'view', activeStroke = null, owner = null, selectedImage = null;
  const undoStacks = new Map(), imagePointers = new Map();
  const canvas = $('ink'), context = canvas.getContext('2d'), sheet = $('sheet'), content = $('content');
  let canvasWidth = 1, canvasHeight = 1;
  const status = message => { $('status').textContent = message; };
  const current = () => {
    const id = pages[index].id;
    if (!state.pages[id] || !Array.isArray(state.pages[id].strokes)) state.pages[id] = {strokes: [], images: {}, copies: []};
    const value = state.pages[id];
    if (!value.images) value.images = {};
    if (!Array.isArray(value.copies)) value.copies = [];
    return value;
  };
  function persist() {
    state.page = index;
    state.updatedAt = Math.max(Date.now(), Number(state.updatedAt || 0) + 1);
    try { localStorage.setItem(storageKey, JSON.stringify(state)); }
    catch (_) { /* downloadable state remains available */ }
  }
  function checkpoint() {
    const id = pages[index].id;
    const stack = undoStacks.get(id) || [];
    stack.push(JSON.stringify(current()));
    if (stack.length > 80) stack.shift();
    undoStacks.set(id, stack);
  }
  function drawStroke(stroke) {
    if (!stroke.points || !stroke.points.length) return;
    context.save();
    context.globalCompositeOperation = stroke.erase ? 'destination-out' : 'source-over';
    context.strokeStyle = stroke.color || '#df2435';
    context.fillStyle = stroke.color || '#df2435';
    context.lineWidth = (stroke.width || 4) * canvasWidth / 1540;
    context.lineCap = context.lineJoin = 'round';
    const [first, ...rest] = stroke.points;
    if (!rest.length) {
      context.beginPath();
      context.arc(first[0] * canvasWidth, first[1] * canvasHeight, context.lineWidth / 2, 0, Math.PI * 2);
      context.fill();
    } else {
      context.beginPath();
      context.moveTo(first[0] * canvasWidth, first[1] * canvasHeight);
      rest.forEach(point => context.lineTo(point[0] * canvasWidth, point[1] * canvasHeight));
      context.stroke();
    }
    context.restore();
  }
  function redraw() {
    context.clearRect(0, 0, canvasWidth, canvasHeight);
    current().strokes.forEach(drawStroke);
    if (activeStroke) drawStroke(activeStroke);
  }
  function resize() {
    if (!Array.isArray(pages[index].sourceLayout)) fitOptions(content);
    const workspace = document.querySelector('.workspace');
    const scale = Math.max(.05, Math.min(workspace.clientWidth / 1600, workspace.clientHeight / 900));
    sheet.style.transform = `translate(-50%,-50%) scale(${scale})`;
    sheet.style.setProperty('--touch-size', Math.max(46, 44 / scale) + 'px');
    const toolbarTop = document.querySelector('.toolbar').getBoundingClientRect().top;
    $('mode-hint').style.bottom = Math.max(78, (sheet.getBoundingClientRect().bottom - toolbarTop + 8) / scale) + 'px';
    const width = sheet.clientWidth, height = sheet.clientHeight;
    if (!width || !height) return;
    canvasWidth = width; canvasHeight = height;
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * ratio); canvas.height = Math.round(height * ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    redraw();
  }
  function coordinates(event) {
    const rect = canvas.getBoundingClientRect();
    return [(event.clientX - rect.left) / rect.width, (event.clientY - rect.top) / rect.height];
  }
  function startStroke(event, source, id) {
    if (!['pen', 'erase'].includes(mode) || owner) return;
    checkpoint(); owner = {source, id};
    activeStroke = {color: $('ink-color').value, width: Number($('ink-width').value) * 1540 / canvasWidth,
      erase: mode === 'erase', points: [coordinates(event)]};
    if (activeStroke.erase) activeStroke.width *= 6;
    redraw();
  }
  function moveStroke(event) {
    if (!activeStroke) return;
    const point = coordinates(event), last = activeStroke.points[activeStroke.points.length - 1];
    if (Math.abs(point[0] - last[0]) + Math.abs(point[1] - last[1]) > 0.00003) activeStroke.points.push(point);
    redraw();
  }
  function endStroke(event) {
    if (!activeStroke) { owner = null; return; }
    if (event && Number.isFinite(event.clientX)) moveStroke(event);
    current().strokes.push(activeStroke); activeStroke = null; owner = null;
    persist(); redraw();
  }
  function penPointerDown(event) {
    // Touch Events own fingers, avoiding duplicate pointer/touch sampling.
    if (event.pointerType === 'touch') return;
    if (event.button !== 0) return;
    startStroke(event, 'pointer', event.pointerId);
    if (owner) {
      event.preventDefault();
      try { canvas.setPointerCapture(event.pointerId); } catch (_) {}
    }
  }
  function penPointerMove(event) {
    if (!owner || owner.source !== 'pointer' || owner.id !== event.pointerId) return;
    event.preventDefault();
    let samples = [];
    try { samples = event.getCoalescedEvents ? event.getCoalescedEvents() : []; } catch (_) {}
    if (!samples.length) samples = [event];
    samples.forEach(moveStroke);
  }
  if ('PointerEvent' in window) {
    canvas.addEventListener('pointerdown', penPointerDown);
    window.addEventListener('pointermove', penPointerMove, {passive: false});
    window.addEventListener('pointerup', event => {
      if (owner && owner.source === 'pointer' && owner.id === event.pointerId) endStroke(event);
    });
    window.addEventListener('pointercancel', event => {
      if (owner && owner.source === 'pointer' && owner.id === event.pointerId) endStroke();
    });
  } else {
    canvas.addEventListener('mousedown', event => { if (event.button === 0) startStroke(event, 'mouse', 0); });
    window.addEventListener('mousemove', event => { if (owner && owner.source === 'mouse') moveStroke(event); });
    window.addEventListener('mouseup', event => { if (owner && owner.source === 'mouse') endStroke(event); });
  }
  canvas.addEventListener('touchstart', event => {
    if (!['pen', 'erase'].includes(mode)) return;
    event.preventDefault();
    if (!owner && event.changedTouches.length) {
      const finger = event.changedTouches[0]; startStroke(finger, 'touch', finger.identifier);
    }
  }, {passive: false});
  window.addEventListener('touchmove', event => {
    if (!owner || owner.source !== 'touch') return;
    const finger = Array.from(event.touches).find(touch => touch.identifier === owner.id);
    if (finger) { event.preventDefault(); moveStroke(finger); }
  }, {passive: false});
  const touchEnd = event => {
    if (!owner || owner.source !== 'touch') return;
    const finger = Array.from(event.changedTouches).find(touch => touch.identifier === owner.id);
    if (finger) { event.preventDefault(); endStroke(event.type === 'touchcancel' ? null : finger); }
  };
  window.addEventListener('touchend', touchEnd, {passive: false});
  window.addEventListener('touchcancel', touchEnd, {passive: false});
  window.addEventListener('blur', () => endStroke());

  function imageState(image) {
    const key = image.dataset.figureId;
    return current().images[key] || (current().images[key] = {x: 0, y: 0, scale: 1});
  }
  function applyImage(image) {
    const value = imageState(image);
    image.style.transform = `translate(${value.x * 1600}px, ${value.y * 1600}px) scale(${value.scale})`;
    image.style.position = image.dataset.copyOf ? (Array.isArray(pages[index].sourceLayout) ? 'absolute' : 'relative') : '';
    if (image.dataset.copyOf && Array.isArray(pages[index].sourceLayout)) { image.style.left = '0'; image.style.top = '0'; }
  }
  function selectImage(image) {
    if (selectedImage) selectedImage.style.outline = '';
    selectedImage = image;
    if (selectedImage) selectedImage.style.outline = '3px solid #1c64e8';
  }
  function baselineImageGesture(image) {
    const points = Array.from(imagePointers.values()).filter(point => point.image === image);
    const value = {...imageState(image)};
    const baseline = {value, points: points.map(p => ({x: p.x, y: p.y, id: p.id}))};
    image._gesture = baseline;
  }
  function imageDown(event, image) {
    if (mode !== 'image' || event.button && event.button !== 0) return;
    event.preventDefault(); event.stopPropagation(); selectImage(image);
    if (!Array.from(imagePointers.values()).some(p => p.image === image)) checkpoint();
    imagePointers.set(event.pointerId, {id: event.pointerId, x: event.clientX, y: event.clientY, image});
    baselineImageGesture(image);
    try { image.setPointerCapture(event.pointerId); } catch (_) {}
  }
  window.addEventListener('pointermove', event => {
    const pointer = imagePointers.get(event.pointerId);
    if (!pointer || mode !== 'image') return;
    event.preventDefault(); pointer.x = event.clientX; pointer.y = event.clientY;
    const image = pointer.image, baseline = image._gesture;
    const currentPoints = Array.from(imagePointers.values()).filter(point => point.image === image);
    if (!baseline || !baseline.points.length) return;
    const oldCenter = baseline.points.reduce((sum, p) => ({x: sum.x + p.x / baseline.points.length, y: sum.y + p.y / baseline.points.length}), {x: 0, y: 0});
    const center = currentPoints.reduce((sum, p) => ({x: sum.x + p.x / currentPoints.length, y: sum.y + p.y / currentPoints.length}), {x: 0, y: 0});
    const value = imageState(image);
    value.x = baseline.value.x + (center.x - oldCenter.x) / sheet.getBoundingClientRect().width;
    value.y = baseline.value.y + (center.y - oldCenter.y) / sheet.getBoundingClientRect().width;
    if (currentPoints.length >= 2 && baseline.points.length >= 2) {
      const distance = points => Math.hypot(points[1].x - points[0].x, points[1].y - points[0].y);
      value.scale = Math.max(.2, Math.min(6, baseline.value.scale * distance(currentPoints) / Math.max(1, distance(baseline.points))));
    }
    applyImage(image);
  }, {passive: false});
  function imageUp(event) {
    const pointer = imagePointers.get(event.pointerId);
    if (!pointer) return;
    imagePointers.delete(event.pointerId); baselineImageGesture(pointer.image); persist();
  }
  window.addEventListener('pointerup', imageUp);
  window.addEventListener('pointercancel', imageUp);
  function bindImage(image, key) {
    image.dataset.figureId = key;
    image.addEventListener('load', resize);
    image.addEventListener('pointerdown', event => imageDown(event, image));
    image.addEventListener('wheel', event => {
      if (mode !== 'image') return;
      event.preventDefault(); selectImage(image); checkpoint();
      const value = imageState(image);
      value.scale = Math.max(.2, Math.min(6, value.scale * Math.exp(-event.deltaY * .0015)));
      applyImage(image); persist();
    }, {passive: false});
    image.addEventListener('dblclick', () => {
      if (mode !== 'image') return;
      checkpoint(); current().images[key] = {x: 0, y: 0, scale: 1}; applyImage(image); persist();
    });
    applyImage(image);
  }
  function render() {
    endStroke(); imagePointers.clear(); selectImage(null);
    content.className = 'content' + (Array.isArray(pages[index].sourceLayout) ? ' source-layout ' + pages[index].sourceLayout.map(name => 'layout-' + name).join(' ') : '');
    content.innerHTML = '<header class="page-head"><h2></h2></header>' + pages[index].html + '<div class="answer-space"></div>';
    content.querySelector('h2').textContent = pages[index].label;
    $('page-counter').textContent = (index + 1) + ' / ' + pages.length;
    content.querySelector('.answer-space').style.setProperty('--lines', pages[index].answerSpace || 0);
    const originals = Array.from(content.querySelectorAll('img.question-image'));
    originals.forEach((image, i) => bindImage(image, 'original-' + i));
    current().copies.forEach(copy => {
      const original = originals[copy.original];
      if (!original) return;
      const image = original.cloneNode(false);
      image.dataset.copyOf = String(copy.original);
      original.parentNode.appendChild(image);
      bindImage(image, copy.id);
    });
    $('page-select').value = String(index);
    $('prev').disabled = index === 0; $('next').disabled = index === pages.length - 1;
    content.querySelectorAll('details').forEach(item => item.addEventListener('toggle', resize));
    resize(); persist();
  }
  function setMode(value) {
    endStroke(); imagePointers.clear(); mode = value;
    sheet.classList.toggle('drawing', ['pen', 'erase'].includes(mode));
    sheet.classList.toggle('images', mode === 'image');
    ['view', 'pen', 'erase', 'image'].forEach(item => $('mode-' + item).classList.toggle('active', mode === item));
    if (mode !== 'image') selectImage(null);
    $('mode-hint').textContent = {view:'浏览 · 可切换画笔或图片手势',pen:'画笔 · 翻页自动保留板书',erase:'橡皮擦 · 可撤销恢复',image:'图片手势 · 拖动 / 双指缩放 / 双击复位'}[mode];
    status({view: '浏览模式：可以阅读、滚动和展开参考答案。', pen: '画笔模式：在题目上直接板书，翻页后笔迹自动保留。', erase: '橡皮擦模式：擦除板书；撤销可恢复。', image: '图片手势：选中图片后拖动、双指捏合或滚轮缩放，双击复位。'}[mode]);
  }
  ['view', 'pen', 'erase', 'image'].forEach(value => $('mode-' + value).onclick = () => setMode(value));
  function changePage(value) { endStroke(); index = Math.max(0, Math.min(pages.length - 1, value)); render(); window.scrollTo(0, 0); }
  pages.forEach((page, i) => {
    const option = document.createElement('option'); option.value = String(i); option.textContent = page.label; $('page-select').appendChild(option);
  });
  let directoryPage = 0;
  function renderDirectory() {
    $('directory-grid').replaceChildren();
    pages.slice(directoryPage * 15, (directoryPage + 1) * 15).forEach((page, offset) => {
      const i = directoryPage * 15 + offset, button = document.createElement('button');
      const number = document.createElement('span'); number.className = 'card-no'; number.textContent = String(i + 1).padStart(2, '0');
      const title = document.createElement('span'); title.className = 'card-title'; title.textContent = page.label;
      button.append(number, title); button.onclick = () => { $('directory').hidden = true; changePage(i); };
      $('directory-grid').appendChild(button);
    });
    $('directory-pages').hidden = pages.length <= 15;
    $('directory-prev').disabled = directoryPage === 0;
    $('directory-next').disabled = (directoryPage + 1) * 15 >= pages.length;
  }
  $('directory-prev').onclick = () => { directoryPage--; renderDirectory(); };
  $('directory-next').onclick = () => { directoryPage++; renderDirectory(); };
  $('prev').onclick = () => changePage(index - 1);
  $('next').onclick = () => changePage(index + 1);
  $('page-select').onchange = event => changePage(Number(event.target.value));
  $('directory-button').onclick = () => { endStroke(); directoryPage = Math.floor(index / 15); renderDirectory(); $('directory').hidden = false; $('more-tools').open = false; };
  $('close-directory').onclick = () => { $('directory').hidden = true; };
  $('undo').onclick = () => {
    endStroke(); const stack = undoStacks.get(pages[index].id);
    if (stack && stack.length) { state.pages[pages[index].id] = JSON.parse(stack.pop()); render(); }
  };
  $('clear').onclick = () => { endStroke(); checkpoint(); current().strokes = []; persist(); redraw(); status('本页板书已清除，可撤销恢复。'); };
  $('reset-images').onclick = () => {
    checkpoint(); current().images = {}; content.querySelectorAll('img.question-image').forEach(applyImage); persist(); status('本页图片已复位。');
  };
  const copyButton = document.createElement('button'); copyButton.textContent = '复制图片'; copyButton.id = 'copy-image';
  const deleteButton = document.createElement('button'); deleteButton.textContent = '删除副本'; deleteButton.id = 'delete-copy';
  $('reset-images').after(copyButton, deleteButton);
  copyButton.onclick = () => {
    if (!selectedImage || mode !== 'image') { status('先切换图片手势并选中图片。'); return; }
    checkpoint();
    const original = selectedImage.dataset.copyOf === undefined ? Number(selectedImage.dataset.figureId.replace('original-', '')) : Number(selectedImage.dataset.copyOf);
    const id = 'copy-' + Date.now() + '-' + Math.random().toString(16).slice(2);
    current().copies.push({id, original});
    const value = imageState(selectedImage);
    current().images[id] = {...value, x: value.x + .035, y: value.y + .025};
    render(); selectImage(content.querySelector('[data-figure-id="' + id + '"]')); persist();
  };
  deleteButton.onclick = () => {
    if (!selectedImage || selectedImage.dataset.copyOf === undefined) { status('选中复制出的图片后可删除副本。'); return; }
    checkpoint(); const id = selectedImage.dataset.figureId;
    current().copies = current().copies.filter(copy => copy.id !== id);
    delete current().images[id]; render(); persist();
  };
  $('fullscreen').onclick = async () => {
    try {
      if (document.fullscreenElement) await document.exitFullscreen(); else await document.documentElement.requestFullscreen();
    } catch (_) { status('当前浏览器限制全屏，可使用浏览器全屏快捷键。'); }
  };
  function download(parts, type, filename) {
    const blob = new Blob(parts, {type}); const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a'); anchor.href = url; anchor.download = filename;
    document.body.appendChild(anchor); anchor.click(); anchor.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }
  const filename = () => document.title.replace(/[\\/:*?"<>|]/g, '_');
  $('save-state').onclick = () => { endStroke(); persist(); download([JSON.stringify(state)], 'application/json', filename() + '-板书.json'); status('板书和图片位置记录已保存。'); };
  $('restore').onclick = () => $('restore-file').click();
  $('restore-file').onchange = async event => {
    const file = event.target.files[0]; if (!file) return;
    try {
      const recovered = JSON.parse(await file.text());
      if (recovered.version !== 1 || !recovered.pages || typeof recovered.pages !== 'object') throw new Error('格式不匹配');
      endStroke(); state = recovered; undoStacks.clear();
      index = Math.max(0, Math.min(pages.length - 1, Number(state.page) || 0));
      render(); status('板书和图片位置已恢复。');
    } catch (error) { status('无法恢复记录：' + error.message); }
    event.target.value = '';
  };
  $('save-html').onclick = () => {
    endStroke(); persist();
    // Serialize only classroom nodes; emit course pages as Blob chunks so large
    // base64 assets are not copied into another enormous concatenated string.
    const parts = ['<!doctype html><html lang="zh-CN">', document.head.outerHTML, '<body>'];
    for (const child of document.body.children) {
      if (child.id === 'course-data') {
        parts.push('<script type="application/json" id="course-data">[');
        pages.forEach((page, i) => parts.push((i ? ',' : '') + JSON.stringify(page).replace(/<\//g, '<\\/')));
        parts.push(']</script>');
      } else if (child.id === 'saved-state') {
        parts.push('<script type="application/json" id="saved-state">', JSON.stringify(state).replace(/<\//g, '<\\/'), '</script>');
      } else if (child.tagName === 'MAIN') {
        const clean = child.cloneNode(true);
        clean.querySelector('#content').replaceChildren();
        clean.querySelector('#directory').hidden = true;
        clean.querySelector('#directory-grid').replaceChildren();
        parts.push(clean.outerHTML);
      } else if (child.classList.contains('toolbar')) {
        const clean = child.cloneNode(true);
        clean.querySelector('#page-select').innerHTML = '';
        clean.querySelector('#more-tools').open = false;
        clean.querySelector('#copy-image')?.remove(); clean.querySelector('#delete-copy')?.remove();
        parts.push(clean.outerHTML);
      } else {
        parts.push(child.outerHTML);
      }
    }
    parts.push('</body></html>');
    download(parts, 'text/html;charset=utf-8', filename() + '-含笔迹.html');
    status('含笔迹 HTML 已保存，离线打开即可恢复全部页面板书和图片位置。');
  };
  window.addEventListener('resize', () => { resize(); content.querySelectorAll('img.question-image').forEach(applyImage); });
  if ('ResizeObserver' in window) new ResizeObserver(resize).observe(sheet);
  render();
  // Expose a tiny read-only inspection surface for offline export QA.
  window.mathCourseware = {pageCount: pages.length, currentPage: () => index, snapshot: () => JSON.parse(JSON.stringify(state))};
})();
