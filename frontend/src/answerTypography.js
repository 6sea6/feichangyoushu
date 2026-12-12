export function normalizeAnswerTypography(root) {
  const upright = /^(?:sin|cos|tan|cot|log|ln|lim|max|min|Rt|SAS|ASA|AAS|SSS|HL|SSA|cm|mm|km|kg|ml|mL|Hz)$/;
  for (const fence of root.querySelectorAll('mfenced[open="{"][close=""]')) {
    if (fence.children.length !== 1 || fence.firstElementChild.localName !== 'mtable') continue;
    const row = root.ownerDocument.createElementNS(fence.namespaceURI, 'mrow');
    const brace = root.ownerDocument.createElementNS(fence.namespaceURI, 'mo');
    brace.textContent = '{';
    row.append(brace,...fence.childNodes);
    fence.replaceWith(row);
  }
  for (const token of root.querySelectorAll('math mi')) {
    const value = token.textContent.trim();
    if (!/^[a-z]+$/i.test(value)) continue;
    if (token.getAttribute('mathvariant') !== 'normal' && !token.closest('[data-math-role],.unit,.math-abbreviation,.item-label') && !(token.closest('.answer-key') && /^[A-D]$/.test(value) && token.closest('.answer-key').textContent.trim() === value) && !upright.test(value)) {
      token.setAttribute('data-math-role', 'variable');
    }
    token.setAttribute('mathvariant', 'normal');
  }
  for (const op of root.querySelectorAll('math mo')) {
    const value = op.textContent.trim(), prev = op.previousElementSibling;
    if (/^[−+±-]$/.test(value) && ['math','mrow','mtd'].includes(op.parentElement.localName) &&
        (!prev || (prev.localName === 'mo' && /^[([{ |,;=<>≤≥≠≈+−×÷±:→-]$/.test(prev.textContent.trim())))) {
      op.setAttribute('form','prefix');
      op.setAttribute('lspace','0em');
      op.setAttribute('rspace','0em');
    }
    if (value === '{' && op.nextElementSibling?.localName === 'mtable') {
      op.setAttribute('stretchy','true');
      op.setAttribute('fence','true');
    }
  }
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const special = [];
  while (walker.nextNode()) {
    const node = walker.currentNode;
    if (/[∥≌①-⑳]/u.test(node.data) && !node.parentElement?.closest('svg,.parallel-symbol,.congruent-symbol,.circled-number')) special.push(node);
  }
  for (const node of special) {
    const parent = node.parentElement, math = parent.closest('math');
    const glyphClass = c => c === '∥' ? 'parallel-symbol' : c === '≌' ? 'congruent-symbol' : 'circled-number';
    if (math) {
      if (/^[∥≌①-⑳]$/u.test(node.data.trim())) {
        parent.classList.add(glyphClass(node.data.trim()));
        parent.setAttribute('mathvariant','normal');
      }
      continue;
    }
    node.replaceWith(...node.data.split(/([∥≌①-⑳])/u).map(text => {
      if (!/^[∥≌①-⑳]$/u.test(text)) return text;
      const span = root.ownerDocument.createElement('span');
      span.className = glyphClass(text);
      span.textContent = text;
      return span;
    }));
  }
  for (const key of root.querySelectorAll('.answer-key')) {
    if (!/^\s*(?:【答案】|答案)/u.test(key.textContent)) (key.querySelector('p') || key).prepend('答案：');
  }
}
