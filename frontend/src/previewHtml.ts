import createDOMPurify from 'dompurify';
import {displayAssetSource} from './displayAssets';

const purifier = createDOMPurify(window);
const tags = ('section div p span h1 h2 h3 h4 h5 h6 br hr img figure figcaption aside ul ol li ' +
  'table caption thead tbody tfoot tr td th b strong i em u sub sup ' +
  'svg g path line polyline polygon circle ellipse rect text tspan defs marker ' +
  'math mi mn mo mrow mfrac msup msub msqrt mroot msubsup munderover munder mover mtable mtr mtd ' +
  'annotation semantics mtext mfenced menclose mspace mpadded mphantom mmultiscripts mstyle none mprescripts').split(' ');
const attributes = ('id class style title alt src width height depth viewBox d x y x1 y1 x2 y2 cx cy r rx ry points ' +
  'fill stroke stroke-width stroke-dasharray stroke-linecap stroke-linejoin transform xmlns display mathvariant ' +
  'encoding colspan rowspan notation columnalign rowalign lspace rspace form stretchy fence separator accent accentunder ' +
  'linethickness open close separators mathsize scriptlevel displaystyle columnspacing rowspacing ' +
  'marker-start marker-mid marker-end markerWidth markerHeight refX refY orient text-anchor').split(' ');
const imageSource = /^(?:\/assets\/[a-f0-9]{64}\.(?:png|webp|svg|jpg|gif)|data:image\/(?:png|jpeg|gif|webp|svg\+xml);base64,[a-z0-9+/=\s]+)$/i;
const paint = /^(?:none|currentColor|transparent|[a-z]+|#[a-f\d]{3,8}|rgba?\([\d.,%\s]+\)|url\(#[\w.:-]+\))$/i;
const lengthProperty = /^(?:width|height|min-width|max-width|min-height|max-height|left|right|top|bottom|font-size|line-height|margin(?:-(?:top|right|bottom|left))?|padding(?:-(?:top|right|bottom|left))?)$/;
const lengths = /^(?:auto|0|-?(?:\d+\.?\d*|\.\d+)(?:px|%|em|rem|pt|mm|ch)?)(?:\s+(?:auto|0|-?[\d.]+(?:px|%|em|rem|pt|mm|ch)?)){0,3}$/i;

function previewStyle(style: string) {
  return style.split(';').filter(declaration => {
    const [property, value, ...extra] = declaration.toLowerCase().split(':').map(part => part.trim());
    if (!value || extra.length) return false;
    if (lengthProperty.test(property)) return lengths.test(value);
    if (['column-gap','row-gap','gap','flex'].includes(property)) return lengths.test(value);
    if (property === 'display') return /^(block|inline|inline-block|flex|inline-flex|grid|inline-grid)$/.test(value);
    if (property === 'align-items') return /^(baseline|center|start|end|stretch)$/.test(value);
    if (property === 'white-space') return /^(normal|nowrap|pre|pre-wrap|pre-line)$/.test(value);
    if (/^border(?:-(?:top|right|bottom|left))?$/.test(property)) {
      return /^\d+(?:\.\d+)?px (?:solid|dashed|dotted) (?:#[a-f\d]{3,8}|[a-z]+)$/.test(value);
    }
    if (property === 'grid-template-columns') {
      return /^(?:\d+(?:\.\d+)?fr(?:\s+\d+(?:\.\d+)?fr)*|repeat\(\s*\d{1,2}\s*,\s*minmax\(\s*0(?:px)?\s*,\s*1fr\s*\)\s*\))$/.test(value);
    }
    if (property === 'text-align') return /^(left|right|center|justify)$/.test(value);
    if (property === 'position') return /^(static|relative|absolute)$/.test(value);
    if (property === 'color' || property === 'background-color') return /^(#[a-f\d]{3,8}|[a-z]+|rgba?\([\d.,%\s]+\))$/.test(value);
    return false;
  }).join(';');
}

purifier.addHook('uponSanitizeAttribute', (element, attr, config) => {
  if (attr.attrName === 'src') {
    attr.keepAttr = element.localName === 'img' && imageSource.test(attr.attrValue);
    if (attr.keepAttr) {
      attr.attrValue = displayAssetSource(attr.attrValue, (config as {assetBase: string}).assetBase);
    }
  } else if (attr.attrName.startsWith('data-preview-')) {
    // These values belong to the layout pass and must originate there.
    attr.keepAttr = false;
  } else if (attr.attrName === 'style') {
    attr.attrValue = previewStyle(attr.attrValue);
    attr.keepAttr = !!attr.attrValue;
  } else if (['fill', 'stroke', 'marker-start', 'marker-mid', 'marker-end'].includes(attr.attrName)) {
    attr.keepAttr = paint.test(attr.attrValue);
  }
});

/** All untrusted preview markup passes this boundary before DOM layout or display. */
export function sanitizePreviewBody(html: string, assetBase: string): HTMLElement {
  const config = {ALLOWED_TAGS: tags, ALLOWED_ATTR: attributes, ALLOW_ARIA_ATTR: false, RETURN_DOM: true as const, assetBase};
  const body = purifier.sanitize(html, config);
  return body instanceof HTMLElement ? body : document.createElement('body');
}
