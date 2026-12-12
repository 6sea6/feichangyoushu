// Paginate intact semantic blocks using the browser's actual text and formula metrics.
// Only exported answer records enter this pass. Saved records already contain the page breaks.
function paginateClassroomAnswers(deck, data) {
  const records = document.getElementById('packed-pages');
  const encode = value => JSON.stringify(value).replace(/</g,'\\u003c');
  for (const record of [...records.children]) {
    if (!record.textContent.includes('data-answer-source=')) continue;
    const template = document.createElement('template');
    template.innerHTML = JSON.parse(record.textContent);
    const slide = template.content.firstElementChild;
    if (!slide.hasAttribute('data-answer-source')) continue;
    const id = slide.id, meta = data.pages[id];
    const body = slide.querySelector('.qtext'), title = slide.querySelector('.slide-title').textContent;
    normalizeAnswerTypography(body);
    // Keep list numbering when a list continues on a new page. Tables, paragraphs
    // and display math stay atomic; wrappers surrounding complete steps can break.
    const units = [];
    function collect(node) {
      if (node.nodeType === Node.TEXT_NODE) {
        if (!node.textContent.trim()) return;
        const paragraph = document.createElement('p'); paragraph.append(node); node = paragraph;
      }
      if (node.matches('.answer-illustration,figure')) {
        const groups = node.querySelectorAll('.figure-group'), caption = node.querySelector(':scope > .figure-caption,:scope > figcaption');
        if (groups.length === 1 && caption) {
          caption.classList.add('figure-caption');
          groups[0].querySelector('.fig-tools').before(caption);
        }
      }
      if (node.matches('.figure-group')) {
        if (!units.length) units.push({nodes:[],figures:[]});
        units.at(-1).figures.push(node);
      } else if (node.matches('div:not(.answer-key),section,figure') && node.childElementCount) {
        [...node.childNodes].forEach(collect);
      } else if (node.matches('ol,ul')) {
        let ordinal = Number(node.getAttribute('start') || 1);
        for (const item of [...node.children]) {
          const list = node.cloneNode(false);
          if (list.localName === 'ol') {
            ordinal = Number(item.getAttribute('value') || ordinal);
            list.start = ordinal++;
          }
          list.append(item); units.push({nodes:[list],figures:[]});
        }
      } else {
        const figures = [...node.querySelectorAll('.figure-group')];
        figures.forEach(g => g.remove());
        if (!node.textContent.trim() && !node.querySelector('math,table,img') && !node.matches('math,table,img')) {
          figures.forEach(collect);
        } else units.push({nodes:[node],figures});
      }
    }
    [...body.childNodes].forEach(collect);
    // Bind short introductions to the first following condition/step.
    for (let i = units.length - 2; i >= 0; --i) {
      const text = units[i].nodes.map(n => n.textContent.trim()).join('');
      const nextHasConditions = units[i+1].nodes.some(n => n.matches('math') || n.querySelector('mtable'));
      if (/^[（(]\d+[)）][：:]?$/u.test(text) || (nextHasConditions && /在.{1,55}中[，,:：.]?$/u.test(text))) {
        const next = units.splice(i + 1, 1)[0];
        units[i].nodes.push(...next.nodes); units[i].figures.push(...next.figures);
      }
    }
    slide.removeAttribute('data-answer-source');
    slide.classList.add('active');
    slide.style.visibility = 'hidden';
    deck.append(slide);
    function arrange(chunk, compact) {
      slide.classList.toggle('compact', compact);
      const figures = chunk.flatMap(unit => unit.figures);
      slide.classList.toggle('right', !!figures.length);
      body.replaceChildren(...chunk.flatMap(unit => unit.nodes));
      slide.querySelectorAll(':scope > .figure-group').forEach(g => g.remove());
      let top = 140;
      for (const group of figures) {
        slide.append(group);
        group.dataset.autoTop = top;
        group.style.top = top + 'px';
        top += group.offsetHeight + 18;
      }
      // The back button's largest supported touch target starts at y=715.
      // Use the same design-space bound across resolutions to keep ink/page IDs stable.
      return body.offsetTop + body.offsetHeight <= 697 && top - 18 <= 770;
    }
    // Several independent drawings may belong to one paragraph. Keep its first
    // drawing beside it and carry surplus drawings to their own continuation.
    for (let i=0;i<units.length;i++) {
      const unit = units[i];
      if (unit.figures.length > 1 && !arrange([unit],true)) {
        const remaining = unit.figures.splice(1);
        units.splice(i+1,0,...remaining.map(figure=>({nodes:[], figures:[figure]})));
      }
    }
    const chunks = [];
    if (arrange(units,false)) chunks.push(units);
    else {
      let chunk = [];
      for (const unit of units) {
        if (chunk.length && !arrange([...chunk,unit],true)) {
          // Prefer a complete numbered subquestion on the next page over a lone
          // continuation line. Fall back to the step boundary for a long proof.
          const lastPart = chunk.findLastIndex(u => /^[（(]\d+[)）]|^[①-⑳]/u.test(u.nodes[0]?.textContent.trim() || ''));
          if (lastPart > 0 && arrange([...chunk.slice(lastPart),unit],true)) {
            chunks.push(chunk.slice(0,lastPart)); chunk = chunk.slice(lastPart);
          } else { chunks.push(chunk); chunk = []; }
        }
        chunk.push(unit);
      }
      chunks.push(chunk);
      // Give a short final conclusion its preceding step when it fits on that page.
      const last = chunks.at(-1), previous = chunks.at(-2);
      if (last.length === 1 && previous?.length > 1) {
        const step = previous.at(-1);
        if (arrange([step,...last],true)) last.unshift(previous.pop());
      }
    }
    const ids = [id];
    for (let i=1;i<chunks.length;i++) {
      let key = id + '-cont-' + (i+1);
      while (Object.hasOwn(data.pages,key)) key += '-part';
      ids.push(key);
    }
    const next = meta.next;
    chunks.forEach((chunk,i) => {
      const compact = !arrange(chunk,false);
      if (compact) arrange(chunk,true);
      const page = slide.cloneNode(true);
      page.removeAttribute('style'); page.classList.remove('active'); page.id = ids[i];
      if (compact) page.dataset.compactReason = '35px 正文或配图超出底部安全间隔';
      const suffix = chunks.length > 1 ? ' · ' + (i+1) + '/' + chunks.length : '';
      page.querySelector('.slide-title').textContent = title + suffix;
      data.pages[page.id] = {...meta, counter:meta.counter+suffix,
        prev:i ? ids[i-1] : meta.prev, next:ids[i+1] || next};
      const destination = i ? record.cloneNode(false) : record;
      destination.id = 'packed-page-'+page.id;
      destination.textContent = encode(page.outerHTML);
      if (i) records.append(destination);
    });
    if (next) data.pages[next].prev = ids.at(-1);
    data.counts.pages += chunks.length-1;
    slide.remove();
  }
  document.getElementById('course-data').textContent = encode(data);
}
