import {sanitizePreviewBody} from './previewHtml';
import {displayAssetSource, previewAssetBase} from './displayAssets';
import {fourOptionLongEdgePx} from './previewStyles';
export {continuousPreviewCss} from './previewStyles';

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

const managedSvgAssetUrl = /^(http:\/\/math-assets\.localhost\/(?:workspace\/|preview\/[a-f0-9]{32}\/)[a-f0-9]{64}\.svg)(?:\?sw=\d+)?$/;

function stripStrokeQuery(source: string | null): string | null {
  if (!source) return source;
  const match = managedSvgAssetUrl.exec(source);
  return match ? match[1] : source;
}

function applyPreviewStrokeUrl(image: HTMLElement, widthPx: number): void {
  const view = image.ownerDocument.defaultView;
  if (!view || !(image instanceof view.HTMLImageElement) || image.closest('.source-panel')) return;
  const raw = image.getAttribute('src');
  const match = raw ? managedSvgAssetUrl.exec(raw) : null;
  if (!match || !Number.isFinite(widthPx) || widthPx <= 0) return;
  const bucket = Math.min(4096, Math.max(20, Math.round(widthPx / 4) * 4));
  const next = `${match[1]}?sw=${bucket}`;
  if (raw !== next) image.setAttribute('src', next);
}

function markFigureSizes(body: HTMLElement, question: PreviewQuestion, assetBase: string, pageId?: string): void {
  const page = question.course_layout?.find(p => p.id === pageId);
  const hints = question.print_layout?.figures || [];
  const kind = question.preview_question_type || question.question_type;
  const references = screenReferences[kind === '选择题' || kind === '填空题' ? 'short' : 'solution'];
  body.querySelectorAll<HTMLElement>(':is(.figure-group,.option-figure) img, :is(.figure-group,.option-figure) > svg').forEach(image => {
    if (image.closest('.source-panel')) return;
    const group = image.closest('.figure-group,.option-figure')!;
    const id = image.getAttribute('data-figure-id') || group.getAttribute('data-figure-id');
    const cleanSrc = stripStrokeQuery(image.getAttribute('src'));
    const matches = (page?.figures || []).filter(f => displayAssetSource(f.src, assetBase) === cleanSrc && (!id || f.id === id));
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

type PreviewRoot = Document | ShadowRoot;

function planFigureSizes(question: HTMLElement) {
  const view = question.ownerDocument.defaultView!;
  const images = Array.from(question.querySelectorAll<HTMLElement>('[data-preview-reference-px]'));
  if (!images.length) return;
  const reference = Math.min(...images.map(image => Number(image.dataset.previewReferencePx)));
  const sizes = images.flatMap(image => {
    let width = 0, height = 0;
    if (image instanceof view.HTMLImageElement) {
      width = image.naturalWidth; height = image.naturalHeight;
    } else if (image instanceof view.SVGSVGElement) {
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
    const edge = image.closest('.four-figure-options') ? Math.min(reference, fourOptionLongEdgePx) : reference;
    const scale = edge / unit;
    const group = image.closest<HTMLElement>('.figure-group,.option-figure');
    if (!group) return [];
    const scaleGroup = image.getAttribute('data-auto-scale-group') || group.getAttribute('data-auto-scale-group') || '';
    return [{image, group, width: width * scale, height: height * scale, rawWidth: width, rawHeight: height, edge, scaleGroup, widthLimit: 340 * columns, heightLimit: 340 * rows}];
  });
  if (!sizes.length) return;
  // Shared-scale same-height option families share one common px/unit scale
  // across the row so wider members keep identical feature scale and height.
  const firstScaleGroup = sizes[0].scaleGroup;
  if (firstScaleGroup && sizes.length > 1 && sizes.every(s => s.scaleGroup === firstScaleGroup)) {
    const sharedUnit = Math.max(...sizes.map(s => Math.max(s.rawWidth, s.rawHeight)));
    if (sharedUnit > 0) {
      for (const s of sizes) {
        const sharedScale = s.edge / sharedUnit;
        s.width = s.rawWidth * sharedScale;
        s.height = s.rawHeight * sharedScale;
      }
    }
  }
  const limit = Math.min(1, ...sizes.flatMap(size => [size.widthLimit / size.width, size.heightLimit / size.height]));
  // A compound bitmap stays intact. Only explicitly recorded independent
  // panels expand its ceiling; keep ordinary rails unchanged and leave room
  // for prose when an expanded compound image shares the text's row.
  const ceiling = Math.max(340, ...sizes.map(size => size.widthLimit));
  const railLimit = Math.min(ceiling, Math.max(340, question.getBoundingClientRect().width * .45));
  return {question, rail: question.querySelector<HTMLElement>(':scope > .continuous-figures'), railLimit, sizes, limit, view};
}

function setStyle(element: HTMLElement, property: string, value: string) {
  if (element.style.getPropertyValue(property) !== value) element.style.setProperty(property, value);
}

function setFigureWidth(image: HTMLElement, width: number) {
  setStyle(image, '--preview-figure-width', `${Math.round(width * 1000) / 1000}px`);
}

/** Fit all dirty previews in phases. Grid column widths depend on the nominal image sizes. */
function fitFigureRoots(roots: PreviewRoot[]): void {
  const questions = roots.flatMap(root => Array.from(root.querySelectorAll<HTMLElement>('.continuous-question')));
  const plans = questions.map(planFigureSizes).filter(plan => plan !== undefined);
  for (const {question, railLimit, sizes, limit} of plans) {
    setStyle(question, '--preview-rail-limit', `${railLimit}px`);
    for (const {image, width} of sizes) setFigureWidth(image, width * limit);
  }

  const measured = plans.map(({rail, sizes, limit, view}) => {
    let gap = 20;
    if (rail && rail.childElementCount > 1) {
      const groups = Array.from(rail.children);
      const totalWidth = groups.reduce((sum, group) => sum + group.getBoundingClientRect().width, 0);
      const spare = (rail.clientWidth - totalWidth) / (groups.length - 1);
      if (spare >= 8) gap = Math.min(20, Math.floor(spare));
    }
    const available = sizes.map(({group, width}) => {
      const style = view.getComputedStyle(group);
      const edges = [style.paddingLeft, style.paddingRight, style.borderLeftWidth, style.borderRightWidth];
      const inner = group.getBoundingClientRect().width - edges.reduce((sum, value) => sum + (parseFloat(value) || 0), 0);
      return inner > 0 ? inner / (width * limit) : 1;
    });
    return {rail, gap, sizes, scale: limit * Math.min(1, ...available)};
  });
  for (const {rail, gap, sizes, scale} of measured) {
    if (rail && rail.childElementCount > 1) setStyle(rail, 'column-gap', `${gap}px`);
    for (const {image, width} of sizes) {
      const renderedWidth = width * scale;
      setFigureWidth(image, renderedWidth);
      applyPreviewStrokeUrl(image, renderedWidth);
    }
  }
}

export function fitPreviewFigures(root: PreviewRoot): void {
  fitFigureRoots([root]);
}

/** Measure max-content widths together, including the actual rendered MathML. */
function fitOptionRoots(roots: PreviewRoot[]): void {
  const groups = roots.flatMap(root => Array.from(root.querySelectorAll<HTMLElement>('.continuous-text-options')));
  const plans = groups.map(group => ({
    group,
    available: group.clientWidth,
    gap: parseFloat(group.ownerDocument.defaultView!.getComputedStyle(group).columnGap) || 0,
    options: Array.from(group.children, node => {
      const option = node as HTMLElement;
      return {option, style: option.style.cssText};
    }),
  }));
  for (const {options} of plans) {
    for (const {option} of options) {
      Object.assign(option.style, {position:'absolute', visibility:'hidden', width:'max-content', maxWidth:'none', whiteSpace:'nowrap'});
    }
  }
  const columns = plans.map(({options, gap, available}) => {
    const widest = Math.max(0, ...options.map(({option}) => option.getBoundingClientRect().width));
    return [4, 2, 1].find(count => widest * count + gap * (count - 1) <= available) || 1;
  });
  plans.forEach(({group, options}, index) => {
    for (const {option, style} of options) option.style.cssText = style;
    setStyle(group, 'grid-template-columns', `repeat(${columns[index]}, minmax(0, 1fr))`);
  });
}

export function fitTextOptions(root: PreviewRoot): void {
  fitOptionRoots([root]);
}

const observedHosts = new Map<HTMLElement, {root: ShadowRoot; width?: number}>();
const dirtyRoots = new Set<ShadowRoot>();
let observer: ResizeObserver | undefined;
let frame: number | undefined;

function schedulePreviewFit(root: ShadowRoot) {
  dirtyRoots.add(root);
  if (frame !== undefined) return;
  frame = requestAnimationFrame(() => {
    frame = undefined;
    const roots = Array.from(dirtyRoots);
    dirtyRoots.clear();
    fitFigureRoots(roots);
    fitOptionRoots(roots);
  });
}

export function observePreviewLayout(host: HTMLElement, root: ShadowRoot): () => void {
  observer ??= new ResizeObserver(entries => {
    for (const entry of entries) {
      const item = observedHosts.get(entry.target as HTMLElement);
      const width = entry.contentRect.width;
      if (item && (item.width === undefined || Math.abs(width - item.width) > 0.5)) {
        item.width = width;
        schedulePreviewFit(item.root);
      }
    }
  });
  const onLoad = () => schedulePreviewFit(root);
  observedHosts.set(host, {root});
  observer.observe(host);
  root.addEventListener('load', onLoad, true);
  schedulePreviewFit(root);
  return () => {
    root.removeEventListener('load', onLoad, true);
    observer?.unobserve(host);
    observedHosts.delete(host);
    dirtyRoots.delete(root);
    if (!observedHosts.size) {
      observer?.disconnect();
      observer = undefined;
      if (frame !== undefined) cancelAnimationFrame(frame);
      frame = undefined;
    }
  };
}

function signature(node: Node): string {
  if (node.nodeType === Node.TEXT_NODE) return (node.textContent || '').replace(/\s+/g, ' ').trim();
  if (!(node instanceof Element)) return '';
  // Preserve element structure and all mathematical attributes, ignoring presentation only.
  const attrs = Array.from(node.attributes).filter(a => a.name !== 'id' && (a.name !== 'style' || !!node.closest('math,svg')))
    .sort((a, b) => a.name.localeCompare(b.name)).map(a => `${a.name}=${JSON.stringify(a.value)}`).join(' ');
  return `<${node.tagName.toLowerCase()} ${attrs}>${Array.from(node.childNodes).map(signature).join('')}</${node.tagName.toLowerCase()}>`;
}

const MATHML_NS = 'http://www.w3.org/1998/Math/MathML';
const TOKEN_MATH_TAGS = new Set(['mi', 'mn', 'mo', 'mtext', 'ms']);

function mathChildNodes(el: Element): ChildNode[] {
  return Array.from(el.childNodes);
}

function mathChildElements(el: Element): Element[] {
  return Array.from(el.children);
}

function isWhitespaceNode(node: ChildNode): boolean {
  return node.nodeType === Node.TEXT_NODE && (node.textContent ?? '').trim() === '';
}

function trimOuterMathWs(nodes: ChildNode[]): ChildNode[] {
  let start = 0;
  let end = nodes.length;
  while (start < end && isWhitespaceNode(nodes[start])) start++;
  while (end > start && isWhitespaceNode(nodes[end - 1])) end--;
  return nodes.slice(start, end);
}

function unwrapMathTransparent(node: ChildNode): ChildNode {
  let cur: ChildNode = node;
  while (cur instanceof Element) {
    const tag = cur.localName.toLowerCase();
    if (tag === 'mrow' || tag === 'mstyle') {
      const inner = trimOuterMathWs(mathChildNodes(cur));
      if (inner.length === 1) {
        cur = inner[0];
        continue;
      }
    }
    break;
  }
  return cur;
}

function parseMathLengthEm(raw: string | null): number | null {
  if (!raw) return null;
  const value = raw.trim();
  if (value === '0') return 0;
  let numStr = '';
  let factor = 1;
  if (value.endsWith('em')) {
    numStr = value.slice(0, -2);
    factor = 1;
  } else if (value.endsWith('ex')) {
    numStr = value.slice(0, -2);
    factor = 0.5;
  } else if (value.endsWith('pt')) {
    numStr = value.slice(0, -2);
    factor = 1 / 10.5;
  } else if (value.endsWith('px')) {
    numStr = value.slice(0, -2);
    factor = 0.75 / 10.5;
  } else {
    return null;
  }
  const n = Number(numStr.trim());
  return Number.isFinite(n) && n >= 0 ? n * factor : null;
}

function isEnclosedLabelChar(text: string): boolean {
  const chars = Array.from(text.trim());
  if (chars.length !== 1) return false;
  const cp = chars[0].codePointAt(0) ?? 0;
  return (cp >= 0x2460 && cp <= 0x2473) || (cp >= 0x2474 && cp <= 0x2487);
}

function isLabelDigits(text: string): boolean {
  return /^[1-9][0-9]?$/.test(text.trim());
}

function isMathHorizontalSeparator(node: ChildNode): boolean {
  const cur = unwrapMathTransparent(node);
  if (cur.nodeType === Node.TEXT_NODE) {
    return (cur.textContent ?? '').trim() === '';
  }
  if (!(cur instanceof Element)) return false;
  const tag = cur.localName.toLowerCase();
  if (tag === 'mspace') {
    const em = parseMathLengthEm(cur.getAttribute('width'));
    return em !== null && em > 0;
  }
  if (TOKEN_MATH_TAGS.has(tag)) {
    const text = cur.textContent ?? '';
    return text.length > 0 && text.trim() === '';
  }
  return false;
}

function isMathExplicitGap(node: ChildNode): boolean {
  const cur = unwrapMathTransparent(node);
  if (cur.nodeType === Node.TEXT_NODE) {
    const text = cur.textContent ?? '';
    return text.length > 0 && text.trim() === '';
  }
  if (!(cur instanceof Element)) return false;
  const tag = cur.localName.toLowerCase();
  if (tag === 'mspace') {
    const em = parseMathLengthEm(cur.getAttribute('width'));
    return em !== null && em >= 0.25;
  }
  if (TOKEN_MATH_TAGS.has(tag)) {
    const text = cur.textContent ?? '';
    return text.length > 0 && text.trim() === '';
  }
  return false;
}

function hasSemanticMathNode(nodes: ChildNode[]): boolean {
  return nodes.some((node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      return (node.textContent ?? '').trim().length > 0;
    }
    if (!(node instanceof Element)) return false;
    const tag = node.localName.toLowerCase();
    if (tag === 'mspace') return false;
    if (tag === 'mrow' || tag === 'mstyle') {
      return hasSemanticMathNode(mathChildNodes(node));
    }
    return (node.textContent ?? '').trim().length > 0 || node.children.length > 0;
  });
}

function cloneTrailingMathPunctuation(node: ChildNode): Node | null {
  const cur = unwrapMathTransparent(node);
  if (cur.nodeType === Node.TEXT_NODE) {
    const t = (cur.textContent ?? '').trim();
    if (t === ',' || t === '，' || t === ';' || t === '；') {
      return cur.ownerDocument!.createTextNode(t);
    }
    return null;
  }
  if (cur instanceof Element) {
    const tag = cur.localName.toLowerCase();
    if ((tag === 'mo' || tag === 'mtext') && !cur.hasAttribute('form')) {
      const t = (cur.textContent ?? '').trim();
      if (t === ',' || t === '，' || t === ';' || t === '；') {
        return cur.cloneNode(true);
      }
    }
  }
  return null;
}

function normalizeLabelElementDom(el: Element): Element {
  const cloned = el.cloneNode(true) as Element;
  const walk = (node: Element) => {
    const tag = node.localName.toLowerCase();
    if (TOKEN_MATH_TAGS.has(tag)) {
      node.setAttribute('mathvariant', 'normal');
      node.textContent = (node.textContent ?? '').trim();
    } else {
      for (const child of mathChildElements(node)) walk(child);
    }
  };
  walk(cloned);
  return cloned;
}

function parseParenNumberToken(text: string): string | null {
  const trimmed = text.trim();
  if (trimmed.startsWith('(') && trimmed.endsWith(')')) {
    const inner = trimmed.slice(1, -1);
    if (isLabelDigits(inner)) return `(${inner.trim()})`;
  }
  if (trimmed.startsWith('（') && trimmed.endsWith('）')) {
    const inner = trimmed.slice(1, -1);
    if (isLabelDigits(inner)) return `（${inner.trim()}）`;
  }
  return null;
}

function mathTokenText(node: ChildNode): [Element, string] | null {
  const cur = unwrapMathTransparent(node);
  if (cur instanceof Element && TOKEN_MATH_TAGS.has(cur.localName.toLowerCase())) {
    return [cur, cur.textContent ?? ''];
  }
  return null;
}

function matchThreeItemParenDom(open: ChildNode, num: ChildNode, close: ChildNode): Node[] | null {
  const openInfo = mathTokenText(open);
  const numInfo = mathTokenText(num);
  const closeInfo = mathTokenText(close);
  if (!openInfo || !numInfo || !closeInfo) return null;
  const [openEl, openText] = openInfo;
  const [numEl, numText] = numInfo;
  const [closeEl, closeText] = closeInfo;
  const openTrim = openText.trim();
  const closeTrim = closeText.trim();
  if (!((openTrim === '(' && closeTrim === ')') || (openTrim === '（' && closeTrim === '）'))) {
    return null;
  }
  const openForm = openEl.getAttribute('form');
  const closeForm = closeEl.getAttribute('form');
  if ((openForm && openForm.toLowerCase() !== 'prefix') || (closeForm && closeForm.toLowerCase() !== 'postfix')) {
    return null;
  }
  if (!isLabelDigits(numText)) return null;
  return [normalizeLabelElementDom(openEl), normalizeLabelElementDom(numEl), normalizeLabelElementDom(closeEl)];
}

function matchSingleParenLabelDom(node: ChildNode): Node[] | null {
  const cur = unwrapMathTransparent(node);
  if (!(cur instanceof Element)) return null;
  const tag = cur.localName.toLowerCase();
  if (tag === 'mfenced') {
    const open = cur.getAttribute('open') ?? '(';
    const close = cur.getAttribute('close') ?? ')';
    const inner = trimOuterMathWs(mathChildNodes(cur));
    if (((open === '(' && close === ')') || (open === '（' && close === '）')) && inner.length === 1) {
      const tok = mathTokenText(inner[0]);
      if (tok && isLabelDigits(tok[1])) {
        return [normalizeLabelElementDom(cur)];
      }
      const unwrapped = unwrapMathTransparent(inner[0]);
      if (unwrapped.nodeType === Node.TEXT_NODE && isLabelDigits(unwrapped.textContent ?? '')) {
        return [normalizeLabelElementDom(cur)];
      }
    }
  }
  if (TOKEN_MATH_TAGS.has(tag) && !cur.hasAttribute('form')) {
    const formatted = parseParenNumberToken(cur.textContent ?? '');
    if (formatted) {
      const cloned = cur.cloneNode(true) as Element;
      cloned.setAttribute('mathvariant', 'normal');
      cloned.textContent = formatted;
      return [cloned];
    }
  }
  if (tag === 'mrow' || tag === 'mstyle') {
    const children = trimOuterMathWs(mathChildNodes(cur));
    if (children.length === 3) {
      return matchThreeItemParenDom(children[0], children[1], children[2]);
    }
  }
  return null;
}

function extractTrailingEquationLabelDom(mtd: Element): { body: Node[]; label: Node[] } | null {
  let items = trimOuterMathWs(mathChildNodes(mtd));
  while (items.length === 1 && items[0] instanceof Element) {
    const tag = items[0].localName.toLowerCase();
    if (tag === 'mrow' || tag === 'mstyle') {
      items = trimOuterMathWs(mathChildNodes(items[0]));
      continue;
    }
    break;
  }
  let end = items.length;
  while (end > 0 && isMathHorizontalSeparator(items[end - 1])) end--;
  let trailingPunct: Node | null = null;
  if (end > 0) {
    trailingPunct = cloneTrailingMathPunctuation(items[end - 1]);
    if (trailingPunct) {
      end--;
      while (end > 0 && isMathHorizontalSeparator(items[end - 1])) end--;
    }
  }
  if (end < 2) return null;

  let labelStart = -1;
  let labelNodes: Node[] | null = null;
  let requireExplicitGap = false;

  const last = unwrapMathTransparent(items[end - 1]);
  if (
    last instanceof Element &&
    TOKEN_MATH_TAGS.has(last.localName.toLowerCase()) &&
    !last.hasAttribute('form') &&
    isEnclosedLabelChar(last.textContent ?? '')
  ) {
    labelStart = end - 1;
    labelNodes = [normalizeLabelElementDom(last)];
  } else if (last.nodeType === Node.TEXT_NODE && isEnclosedLabelChar(last.textContent ?? '')) {
    const mtext = mtd.ownerDocument.createElementNS(MATHML_NS, 'mtext');
    mtext.setAttribute('mathvariant', 'normal');
    mtext.textContent = (last.textContent ?? '').trim();
    labelStart = end - 1;
    labelNodes = [mtext];
  } else {
    const single = matchSingleParenLabelDom(items[end - 1]);
    if (single) {
      labelStart = end - 1;
      labelNodes = single;
      requireExplicitGap = true;
    } else if (end >= 4) {
      const three = matchThreeItemParenDom(items[end - 3], items[end - 2], items[end - 1]);
      if (three) {
        labelStart = end - 3;
        labelNodes = three;
        requireExplicitGap = true;
      }
    }
  }
  if (!labelNodes || labelStart < 0) return null;

  let bodyEnd = labelStart;
  let hasExplicitGap = false;
  while (bodyEnd > 0 && isMathHorizontalSeparator(items[bodyEnd - 1])) {
    if (isMathExplicitGap(items[bodyEnd - 1])) hasExplicitGap = true;
    bodyEnd--;
  }
  if (requireExplicitGap && !hasExplicitGap) return null;
  const bodySlice = items.slice(0, bodyEnd);
  if (!hasSemanticMathNode(bodySlice)) return null;
  if (trailingPunct) labelNodes.push(trailingPunct);
  return { body: bodySlice.map((n) => n.cloneNode(true)), label: labelNodes };
}

export function alignMathSystemLabels(root: ParentNode): void {
  const validAlign = new Set(['left', 'center', 'right']);
  for (const mtable of Array.from(root.querySelectorAll('mtable'))) {
    const mtableChildren = mathChildNodes(mtable);
    if (!mtableChildren.every((c) => isWhitespaceNode(c) || (c instanceof Element && c.localName.toLowerCase() === 'mtr'))) {
      continue;
    }
    const rows: Element[] = [];
    const rowMtds: Element[] = [];
    let valid = true;
    for (const row of mathChildElements(mtable)) {
      const rChildren = mathChildNodes(row);
      if (!rChildren.every((c) => isWhitespaceNode(c) || (c instanceof Element && c.localName.toLowerCase() === 'mtd'))) {
        valid = false;
        break;
      }
      const cells = mathChildElements(row);
      if (cells.length !== 1) {
        valid = false;
        break;
      }
      rows.push(row);
      rowMtds.push(cells[0]);
    }
    if (!valid || rowMtds.length < 2) continue;

    const specifiedFirst = mtable.getAttribute('columnalign')?.trim().split(/\s+/)[0]?.toLowerCase() || null;
    if (specifiedFirst && !validAlign.has(specifiedFirst)) continue;
    let col0Explicit: string | null = specifiedFirst;
    let hasExplicit = specifiedFirst !== null;
    for (const mtd of rowMtds) {
      const align = mtd.getAttribute('columnalign')?.trim().toLowerCase() || null;
      if (!align) continue;
      if (!validAlign.has(align)) {
        valid = false;
        break;
      }
      hasExplicit = true;
      if (col0Explicit && col0Explicit !== align) {
        valid = false;
        break;
      }
      col0Explicit = align;
    }
    if (!valid) continue;
    const resolvedCol0 = col0Explicit ?? 'center';
    if (resolvedCol0 === 'right') continue;
    const col0Align = hasExplicit ? resolvedCol0 : 'left';

    const extracted = rowMtds.map((mtd) => extractTrailingEquationLabelDom(mtd));
    if (extracted.filter(Boolean).length < 2) continue;

    mtable.setAttribute('columnalign', `${col0Align} left`);
    const doc = mtable.ownerDocument;
    rows.forEach((row, index) => {
      const originalMtd = rowMtds[index];
      originalMtd.setAttribute('columnalign', col0Align);
      const labelMtd = doc.createElementNS(MATHML_NS, 'mtd');
      labelMtd.setAttribute('columnalign', 'left');
      const split = extracted[index];
      if (split) {
        originalMtd.replaceChildren(...split.body);
        labelMtd.replaceChildren(...split.label);
      }
      row.replaceChildren(originalMtd, labelMtd);
    });
  }
}

// The content stays private. Only objects created after sanitization can be displayed.
declare const preparedTag: unique symbol;
export type PreparedPreview = {readonly [preparedTag]: true};
const preparedBodies = new WeakMap<PreparedPreview, HTMLElement>();
type CachedPreview = {
  assetBase: string;
  hasPages: boolean;
  kind?: string;
  stem?: string;
  courseLayout: PreviewQuestion['course_layout'];
  printLayout: PreviewQuestion['print_layout'];
  preview: PreparedPreview;
};
const continuousCache = new WeakMap<object, CachedPreview>();

function preparedBody(body: HTMLElement): PreparedPreview {
  const preview = Object.freeze({}) as PreparedPreview;
  preparedBodies.set(preview, body);
  return preview;
}

export function preparePreview(input?: PreparedPreview | string, previewId?: string): PreparedPreview {
  if (input && typeof input === 'object' && preparedBodies.has(input)) return input;
  const source = typeof input === 'string' && input || '<p style="color:#87968e">暂无内容</p>';
  const body = sanitizePreviewBody(source, previewAssetBase(previewId));
  groupFigureOptions(body, true);
  if (body.querySelector('mtable')) alignMathSystemLabels(body);
  return preparedBody(body);
}

export function previewMarkup(preview: PreparedPreview): string {
  return preparedBodies.get(preview)?.innerHTML ?? '';
}

export function mountPreview(target: HTMLElement, preview: PreparedPreview): void {
  const body = preparedBodies.get(preview);
  target.replaceChildren(...Array.from(body?.childNodes ?? [], node => target.ownerDocument.importNode(node, true)));
}

// Legacy slides store consecutive option figures beside the text. Newer markup
// may already wrap them. Keep the labels with their pictures in both previews.
function groupFigureOptions(body: HTMLElement, fourOnly = false) {
  for (const first of body.querySelectorAll('.option-figure')) {
    if (first.closest('.source-panel') || first.previousElementSibling?.matches('.option-figure')) continue;
    const cells: Element[] = [];
    for (let cell: Element | null = first; cell?.matches('.option-figure'); cell = cell.nextElementSibling) cells.push(cell);
    const four = cells.length === 4 && cells.every(cell => cell.querySelectorAll('img,svg').length === 1);
    if (fourOnly && !four) continue;
    let row = first.parentElement!;
    if (!row.matches('.options,.graphic-options,.continuous-options') || row.children.length !== cells.length) {
      row = document.createElement('div');
      first.before(row);
      row.append(...cells);
    }
    row.classList.add('continuous-options');
    if (!four) continue;
    row.classList.add('four-figure-options');
    row.style.removeProperty('grid-template-columns');
    for (const cell of cells) {
      const image = cell.querySelector<HTMLElement>('img,svg')!;
      const bounds = image instanceof SVGSVGElement ? image.viewBox.baseVal : undefined;
      const width = bounds?.width || Number(image.getAttribute('width'));
      const height = bounds?.height || Number(image.getAttribute('height'));
      if (width > 0 && height > 0) {
        const fraction = width / Math.max(width, height);
        // Also works before image decode and in a script-free comparison iframe.
        image.style.setProperty('--preview-option-width', `min(${fraction * 100}%, ${fraction * fourOptionLongEdgePx}px)`);
      }
    }
  }
}

export function prepareContinuousQuestion(question: PreviewQuestion, previewId?: string): PreparedPreview {
  const assetBase = previewAssetBase(previewId);
  // A shallow question copy shares its immutable pages or layout. An edited draft
  // can reuse the saved id/revision, so check every input that affects its display.
  const pageSource = question.pages?.length ? question.pages : undefined;
  const key = pageSource ?? question.course_layout ?? question.print_layout ?? question;
  const kind = question.preview_question_type || question.question_type;
  const stem = pageSource ? undefined : question.stem_html;
  const cached = continuousCache.get(key);
  if (cached && cached.hasPages === !!pageSource && cached.assetBase === assetBase && cached.kind === kind && cached.stem === stem &&
      cached.courseLayout === question.course_layout && cached.printLayout === question.print_layout) {
    return cached.preview;
  }
  const pages = question.pages?.length ? question.pages.map(p => p.html) : [question.stem_html || ''];
  const output = document.createElement('div');
  output.className = 'continuous-question';
  const text = document.createElement('div'); text.className = 'continuous-text';
  const figures = document.createElement('aside'); figures.className = 'continuous-figures';
  const images = new Set<string>();
  let firstPrefix: string[] = [];
  let previousSummary: Element | null = null;
  pages.forEach((html, pageIndex) => {
    const body = sanitizePreviewBody(typeof html === 'string' ? html : '', assetBase);
    markFigureSizes(body, question, assetBase, question.pages?.[pageIndex]?.id);
    alignMathSystemLabels(body);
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
    // Discard slide coordinates before moving any rail out of the source body.
    // Otherwise its old inline width can reserve space beside the fitted image.
    body.querySelectorAll<HTMLElement>('*').forEach(el => {
      if (el.closest('math,svg') || el.matches('math,svg')) return;
      ['height','min-height','max-height','top','left','right','bottom','position','transform','padding-top','padding-bottom','margin-top','margin-bottom','width'].forEach(prop => el.style.removeProperty(prop));
      if (!el.getAttribute('style')) el.removeAttribute('style');
    });
    groupFigureOptions(body);
    body.querySelectorAll('.figure-group').forEach(group => {
      const imgs = Array.from(group.querySelectorAll('img,svg')).filter(image => !image.parentElement?.closest('svg'));
      // Extract independent figures only; source-page screenshots remain with their transcription.
      if (group.closest('.option-figure,.source-panel') || !imgs.length) return;
      const caption = Array.from(group.querySelectorAll('.figure-caption,figcaption')).map(signature).join('');
      const keys = imgs.map(img => `${img.tagName.toLowerCase() === 'svg' ? signature(img) : img.getAttribute('src') || ''}\u0000${caption}`);
      if (keys.every(key => images.has(key))) { group.remove(); return; }
      if (keys.some(key => images.has(key))) return; // Preserve mixed/new image groups intact.
      keys.forEach(key => images.add(key)); figures.append(group);
    });
    const summary = body.firstElementChild;
    if (summary?.matches('.continuation-summary') && previousSummary?.isEqualNode(summary)) summary.remove();
    previousSummary = summary?.matches('.continuation-summary') ? summary : null;
    const section = document.createElement('div'); section.className = 'continuous-section';
    section.append(...Array.from(body.childNodes)); text.append(section);
  });
  output.append(text); if (figures.childNodes.length) output.append(figures);
  if (figures.childElementCount > 1) output.classList.add('continuous-multiple-figures');
  const body = document.createElement('div');
  body.append(output);
  const preview = preparedBody(body);
  continuousCache.set(key, {
    hasPages:!!pageSource, assetBase, kind, stem, courseLayout:question.course_layout, printLayout:question.print_layout, preview,
  });
  return preview;
}

/** String adapter for callers that render a standalone preview document. */
export function continuousQuestionHtml(question: PreviewQuestion): string {
  return previewMarkup(prepareContinuousQuestion(question));
}
