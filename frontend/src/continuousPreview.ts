type FigureHint = {id: string; role?: string; complexity?: string; panel_grid?: {rows: number; columns: number}};
export type PreviewQuestion = {
  stem_html?: string; pages?: { id?: string; html: string }[];
  question_type?: string; preview_question_type?: string;
  course_layout?: {id: string; figures?: {id: string; src: string}[]}[];
  print_layout?: {figures?: FigureHint[]} | null;
};

// Screen geometry is independent of paper millimetres and classroom slide sizing.
const screenReferences = {short: [200, 225, 250], solution: [240, 265, 290]};
const levels = ['simple', 'standard', 'complex'];

function markFigureSizes(body: HTMLElement, question: PreviewQuestion, pageId?: string): void {
  const page = question.course_layout?.find(p => p.id === pageId);
  const hints = question.print_layout?.figures || [];
  const kind = question.preview_question_type || question.question_type;
  const references = screenReferences[kind === '选择题' || kind === '填空题' ? 'short' : 'solution'];
  body.querySelectorAll<HTMLElement>('.figure-group img, .figure-group > svg').forEach(image => {
    if (image.closest('.source-panel')) return;
    const group = image.closest('.figure-group')!;
    const id = image.getAttribute('data-figure-id') || group.getAttribute('data-figure-id');
    const matches = (page?.figures || []).filter(f => f.src === image.getAttribute('src') && (!id || f.id === id));
    // An edited or ambiguous reference must never borrow another picture's hint.
    const hint = matches.length === 1 ? hints.find(h => h.id === matches[0].id) : undefined;
    const sourceRole = hint?.role || image.getAttribute('data-print-role') || group.getAttribute('data-print-role');
    const role = ['diagram','grid','composite','flowchart','option'].includes(sourceRole || '') ? sourceRole! : 'diagram';
    const sourceLevel = hint?.complexity || image.getAttribute('data-print-complexity') || group.getAttribute('data-print-complexity');
    const level = levels.includes(sourceLevel || '') ? sourceLevel! : role === 'grid' ? 'complex' : 'standard';
    image.dataset.previewRole = role;
    image.dataset.previewComplexity = level;
    image.dataset.previewReferencePx = String(references[levels.indexOf(level)]);
    const grid = hint?.panel_grid || {
      rows:Number(image.getAttribute('data-print-panel-rows') || group.getAttribute('data-print-panel-rows')),
      columns:Number(image.getAttribute('data-print-panel-columns') || group.getAttribute('data-print-panel-columns')),
    };
    if (role === 'composite' && grid && [grid.rows, grid.columns].every(n => Number.isInteger(n) && n >= 1 && n <= 16)) {
      image.dataset.previewPanelRows = String(grid.rows);
      image.dataset.previewPanelColumns = String(grid.columns);
    }
  });
}

/** Fit the whole question together, starting from intrinsic sizes on every resize. */
export function fitPreviewFigures(doc: Document): void {
  doc.querySelectorAll<HTMLElement>('.continuous-question').forEach(question => {
    const images = Array.from(question.querySelectorAll<HTMLElement>('[data-preview-reference-px]'));
    if (!images.length) return;
    const reference = Math.min(...images.map(image => Number(image.dataset.previewReferencePx)));
    const sizes = images.flatMap(image => {
      let width = 0, height = 0;
      if (image instanceof doc.defaultView!.HTMLImageElement) {
        width = image.naturalWidth; height = image.naturalHeight;
      } else if (image instanceof doc.defaultView!.SVGSVGElement) {
        width = image.viewBox.baseVal.width || image.width.baseVal.value;
        height = image.viewBox.baseVal.height || image.height.baseVal.value;
      }
      if (!(width > 0 && height > 0)) return [];
      const option = !!image.closest('.option-figure');
      const rows = !option ? Number(image.dataset.previewPanelRows || 1) : 1;
      const columns = !option ? Number(image.dataset.previewPanelColumns || 1) : 1;
      const hasPanels = !option && !!image.dataset.previewPanelRows;
      const shortSide = !option && ['composite', 'flowchart'].includes(image.dataset.previewRole || '');
      const unit = hasPanels ? Math.max(width / columns, height / rows)
        : shortSide ? Math.min(width, height) : Math.max(width, height);
      const scale = reference / unit;
      return [{image, width: width * scale, height: height * scale, widthLimit: 340 * columns, heightLimit: 340 * rows}];
    });
    const limit = Math.min(1, ...sizes.flatMap(size => [size.widthLimit / size.width, size.heightLimit / size.height]));
    // A compound bitmap stays intact. Only explicitly recorded independent
    // panels expand its ceiling; keep ordinary rails unchanged and leave room
    // for prose when an expanded compound image shares the text's row.
    const ceiling = Math.max(340, ...sizes.map(size => size.widthLimit));
    const railLimit = Math.min(ceiling, Math.max(340, question.getBoundingClientRect().width * .45));
    question.style.setProperty('--preview-rail-limit', `${railLimit}px`);
    const setWidth = (image: HTMLElement, width: number) => {
      const value = `${Math.round(width * 1000) / 1000}px`;
      if (image.style.getPropertyValue('--preview-figure-width') !== value) image.style.setProperty('--preview-figure-width', value);
    };
    // Reset to the shared nominal sizes before measuring columns. Measuring the
    // previous shrunken rail would prevent it growing again in a wider window.
    sizes.forEach(({image,width}) => setWidth(image, width * limit));
    const available = sizes.map(({image,width}) => {
      const group = image.closest('.figure-group')!;
      const style = doc.defaultView!.getComputedStyle(group);
      const inner = group.getBoundingClientRect().width - ['paddingLeft','paddingRight','borderLeftWidth','borderRightWidth']
        .reduce((sum, key) => sum + (parseFloat(style[key as keyof CSSStyleDeclaration] as string) || 0), 0);
      return inner > 0 ? inner / (width * limit) : 1;
    });
    const fit = Math.min(1, ...available);
    sizes.forEach(({image,width}) => setWidth(image, width * limit * fit));
  });
}

/** Choose whole rows from the options' rendered text/MathML widths in this preview. */
export function fitTextOptions(doc: Document): void {
  doc.querySelectorAll<HTMLElement>('.continuous-text-options').forEach(group => {
    const widths = Array.from(group.children).map(option => {
      const el = option as HTMLElement, saved = el.style.cssText;
      Object.assign(el.style, {position:'absolute', visibility:'hidden', width:'max-content', maxWidth:'none', whiteSpace:'nowrap'});
      const width = el.getBoundingClientRect().width;
      el.style.cssText = saved;
      return width;
    });
    const gap = parseFloat(doc.defaultView!.getComputedStyle(group).columnGap);
    const widest = Math.max(...widths);
    const columns = [4, 2, 1].find(count => widest * count + gap * (count - 1) <= group.clientWidth) || 1;
    group.style.gridTemplateColumns = `repeat(${columns}, minmax(0, 1fr))`;
  });
}

function signature(node: Node): string {
  if (node.nodeType === Node.TEXT_NODE) return (node.textContent || '').replace(/\s+/g, ' ').trim();
  if (!(node instanceof Element)) return '';
  // Preserve element structure and all mathematical attributes, ignoring presentation only.
  const attrs = Array.from(node.attributes).filter(a => a.name !== 'id' && (a.name !== 'style' || !!node.closest('math,svg')))
    .sort((a, b) => a.name.localeCompare(b.name)).map(a => `${a.name}=${JSON.stringify(a.value)}`).join(' ');
  return `<${node.tagName.toLowerCase()} ${attrs}>${Array.from(node.childNodes).map(signature).join('')}</${node.tagName.toLowerCase()}>`;
}

export function continuousQuestionHtml(question: PreviewQuestion): string {
  const pages = question.pages?.length ? question.pages.map(p => p.html) : [question.stem_html || ''];
  const output = document.createElement('div');
  output.className = 'continuous-question';
  const text = document.createElement('div'); text.className = 'continuous-text';
  const figures = document.createElement('aside'); figures.className = 'continuous-figures';
  const images = new Set<string>();
  let firstPrefix: string[] = [];
  pages.forEach((html, pageIndex) => {
    const body = new DOMParser().parseFromString(html, 'text/html').body;
    markFigureSizes(body, question, question.pages?.[pageIndex]?.id);
    body.querySelectorAll('.slide-head,script,style').forEach(el => el.remove());
    // Only exact, content-free continuation notices are removed.
    body.querySelectorAll('p').forEach(el => {
      if (/^在(?:上一页|本题)(?:给定)?的条件下[：:]?$/.test((el.textContent || '').trim())) el.remove();
    });
    // Transcribed underscores already draw a line; use the blank's border once, at the same length.
    body.querySelectorAll<HTMLElement>('.blank').forEach(blank => {
      const em=Number(blank.dataset.blankWidthEm);
      if(Number.isFinite(em)&&em>0&&em<=200&&!blank.style.width&&!blank.style.minWidth)blank.style.minWidth=`${em}em`;
      const line = (blank.textContent || '').trim();
      if (/^[_＿]+$/.test(line)) {
        blank.style.minWidth = `${line.length}ch`;
        blank.textContent = '';
      }
    });
    const paragraphs = Array.from(body.querySelectorAll('.qtext > p, .editable-transcription > p, .qtext > .editable-transcription > p'));
    const leading: Element[] = [];
    for (const p of paragraphs) {
      if (/^[（(]\s*\d+\s*[）)]/.test((p.textContent || '').trim()) || p.classList.contains('option')) break;
      leading.push(p);
    }
    if (pageIndex === 0) firstPrefix = leading.map(signature);
    else {
      for (let i = 0; i < leading.length && i < firstPrefix.length; i++) {
        if (signature(leading[i]) !== firstPrefix[i]) break;
        leading[i].remove();
      }
    }
    // Group only an uninterrupted, explicitly labelled A/B/C/D option sequence.
    body.querySelectorAll('p.option').forEach(first => {
      if (first.closest('.continuous-text-options')) return;
      const options: Element[] = [];
      let option: Element | null = first;
      for (const label of ['A', 'B', 'C', 'D']) {
        if (!option?.matches('p.option') || option.querySelector(':scope > .option-label')?.textContent?.trim().replace(/[.．、:：]$/, '') !== label) return;
        options.push(option); option = option.nextElementSibling;
      }
      const group = document.createElement('div'); group.className = 'continuous-text-options';
      first.before(group); group.append(...options);
    });
    body.querySelectorAll('.figure-group').forEach(group => {
      const imgs = Array.from(group.querySelectorAll('img,svg')).filter(image => !image.parentElement?.closest('svg'));
      // Extract independent figures only; source-page screenshots remain with their transcription.
      if (group.matches('.option-figure') || group.closest('.source-panel') || !imgs.length) return;
      const caption = Array.from(group.querySelectorAll('.figure-caption,figcaption')).map(signature).join('');
      const keys = imgs.map(img => `${img.tagName.toLowerCase() === 'svg' ? signature(img) : img.getAttribute('src') || ''}\u0000${caption}`);
      if (keys.every(key => images.has(key))) { group.remove(); return; }
      if (keys.some(key => images.has(key))) return; // Preserve mixed/new image groups intact.
      keys.forEach(key => images.add(key)); figures.append(group);
    });
    // Option diagrams belong to their answers, in source order, rather than the figure rail.
    body.querySelectorAll('.option-figure').forEach(first => {
      if (first.closest('.continuous-options')) return;
      const options = document.createElement('div'); options.className = 'continuous-options';
      first.before(options);
      let option: Element | null = first;
      while (option?.matches('.option-figure')) {
        const next: Element | null = option.nextElementSibling;
        options.append(option);
        option = next;
      }
    });
    body.querySelectorAll<HTMLElement>('*').forEach(el => {
      if (el.closest('math,svg') || el.matches('math,svg')) return;
      ['height','min-height','max-height','top','left','right','bottom','position','transform','padding-top','padding-bottom','margin-top','margin-bottom','width'].forEach(prop => el.style.removeProperty(prop));
      if (!el.getAttribute('style')) el.removeAttribute('style');
    });
    const section = document.createElement('div'); section.className = 'continuous-section';
    section.append(...Array.from(body.childNodes)); text.append(section);
  });
  output.append(text); if (figures.childNodes.length) output.append(figures);
  return output.outerHTML;
}

export const continuousPreviewCss = `
.continuous-question{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:18px;align-items:start}
.continuous-figures{width:max-content;max-width:var(--preview-rail-limit,340px);min-width:0;justify-self:end}
.continuous-question:not(:has(.continuous-figures)){grid-template-columns:minmax(0,1fr)}
.continuous-text,.continuous-section,.continuous-question .qtext,.continuous-question .source-page,.continuous-question .fixed-source-question{height:auto!important;min-height:0!important;max-height:none!important;padding:0!important;position:static!important;inset:auto!important;transform:none!important;overflow:visible!important;max-width:100%!important;width:auto!important}
.continuous-question .figure-group{float:none!important;display:block!important;padding:0!important;margin:0 0 12px!important;max-width:100%!important}
.continuous-question .figure-group>img,.continuous-question .figure-group>svg{display:block}
.continuous-figures>.figure-group:last-child{margin-bottom:0!important}
.continuous-question .continuous-figures img,.continuous-question .continuous-figures svg{max-width:100%!important;max-height:none!important;width:var(--preview-figure-width,265px)!important;height:auto!important;object-fit:contain}
.continuous-options{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:14px;margin:14px 0}
.continuous-text-options{display:grid;grid-template-columns:minmax(0,1fr);gap:10px 16px;margin:10px 0;align-items:baseline}
.continuous-text-options>p.option{margin:0;min-width:0}
.continuous-text-options .option-label{margin-right:6px}
.continuous-question .continuous-options .option-figure{display:flex!important;flex-direction:column;align-items:center;justify-content:flex-end;gap:6px;margin:0!important;min-width:0}
.continuous-question .continuous-options .option-figure img,.continuous-question .continuous-options .option-figure svg{max-width:100%!important;max-height:none!important;width:var(--preview-figure-width,225px)!important;height:auto!important;object-fit:contain}
@media(max-width:700px){.continuous-options{grid-template-columns:repeat(2,minmax(0,1fr))}}
.continuous-question .source-panel{clear:both}.continuous-section:empty{display:none}
@media(max-width:600px){.continuous-question{grid-template-columns:minmax(0,1fr)}.continuous-figures{max-width:100%;justify-self:end}}
`;
