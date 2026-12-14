import { readFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

const defaultModule =
  'F:/LAB/AGENT/antigravity/scratch/svgo-tool/node_modules/svgo/lib/svgo-node.js';
let modulePath = process.env.MATH_BANK_SVGO_MODULE || defaultModule;
let jsonLines = false;
const args = process.argv.slice(2);
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--json-lines') {
    jsonLines = true;
  } else if (args[i] === '--svgo-module' && args[i + 1]) {
    modulePath = args[++i];
  } else {
    throw new Error(`Unknown or incomplete argument: ${args[i]}`);
  }
}
const { optimize } = await import(pathToFileURL(modulePath).href);
if (typeof optimize !== 'function') throw new Error('SVGO module must export optimize()');

function roundMatrixPreserveSyntax(precision) {
  return {
    name: 'roundMatrixPreserveSyntax',
    fn: () => ({
      element: {
        enter(node) {
          const transform = node.attributes.transform;
          if (node.name !== 'use' || !transform?.startsWith('matrix(') || !transform.endsWith(')')) {
            return;
          }
          const numbers = transform.slice(7, -1).trim().split(/[,\s]+/);
          if (numbers.length !== 6 || !numbers.every(
            value => /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(value)
              && Number.isFinite(Number(value)),
          )) return;
          const rounded = numbers.map(value => Number(Number(value).toFixed(precision)));
          node.attributes.transform = `matrix(${rounded.join(',')})`;
        },
      },
    }),
  };
}

// The panel generator represents spacing glyphs with a zero-length path.
// SVGO can reduce that path to a move and later remove every use that refers to it.
// Shield the definition during each pass, then restore its exact geometry before serialization.
const spacingPaths = new WeakMap();
const glyphText = new WeakMap();
const protectPanelGlyphs = {
  name: 'protectPanelGlyphs',
  fn: root => {
    const svg = root.children.find(node => node.type === 'element');
    if (svg?.name !== 'svg' || svg.attributes['data-body-font-size'] == null) return;
    return {
      element: {
        enter(node, parent) {
          if (node.name === 'use' && node.attributes['data-text'] !== undefined) {
            // cleanupAttrs trims Unicode spacing and removeEmptyAttrs then drops the attribute.
            glyphText.set(node, node.attributes['data-text']);
          }
          if (parent.name === 'defs' && node.name === 'path' && node.attributes.id
              && Object.keys(node.attributes).length === 2 && node.attributes.d === 'M0 0V0Z') {
            spacingPaths.set(node, node.attributes.d);
            node.attributes.d = 'M0 0h1v1z';
          }
        },
      },
    };
  },
};
const restorePanelGlyphs = {
  name: 'restorePanelGlyphs',
  fn: () => ({
    element: {
      enter(node) {
        const original = spacingPaths.get(node);
        if (original !== undefined) node.attributes.d = original;
        const text = glyphText.get(node);
        if (text !== undefined) node.attributes['data-text'] = text;
      },
    },
  }),
};

const appSafeP4 = {
  multipass: true,
  floatPrecision: 4,
  plugins: [
    protectPanelGlyphs,
    {
      name: 'preset-default',
      params: {
        floatPrecision: 4,
        overrides: {
          convertTransform: false,
          collapseGroups: false,
          cleanupNumericValues: { convertToPx: false },
          removeUnknownsAndDefaults: { keepDataAttrs: true, keepAriaAttrs: true, keepRoleAttr: true },
          cleanupIds: { minify: true, preserve: [] },
          convertPathData: {
            floatPrecision: 4,
            transformPrecision: 4,
            makeArcs: false,
            forceAbsolutePath: false,
          },
        },
      },
    },
    'removeXMLProcInst',
    roundMatrixPreserveSyntax(2),
    restorePanelGlyphs,
  ],
};

if (jsonLines) {
  // One JSON string per request. A null response rejects just that asset.
  process.stdout.write('true\n');
  for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
    let result = null;
    try {
      result = optimize(JSON.parse(line), appSafeP4).data;
    } catch {
      // Callers retain the original SVG on per-asset failure.
    }
    const reply = JSON.stringify(result) + '\n';
    await new Promise((resolve, reject) => {
      process.stdout.write(reply, error => error ? reject(error) : resolve());
    });
  }
} else {
  const input = new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(0));
  process.stdout.write(optimize(input, appSafeP4).data);
}
