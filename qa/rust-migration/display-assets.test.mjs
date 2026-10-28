import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';

const frontendRequire = createRequire(new URL('../../frontend/package.json', import.meta.url));
const typescript = frontendRequire('typescript');
const path = new URL('../../frontend/src/displayAssets.ts', import.meta.url);
assert.ok(existsSync(path), 'The display layer must map logical managed assets without changing question records');
const source = await readFile(path, 'utf8');
const transpiled = typescript.transpileModule(source, {
  compilerOptions: { module: typescript.ModuleKind.CommonJS, target: typescript.ScriptTarget.ES2022 },
  fileName: 'displayAssets.ts', reportDiagnostics: true,
});
assert.deepEqual(transpiled.diagnostics, []);
const loaded = { exports: {} };
new Function('exports', 'require', 'module', transpiled.outputText)(loaded.exports, frontendRequire, loaded);
const { displayAssetHtml } = loaded.exports;
const previousMarker = globalThis.isTauri;
const digest = 'a'.repeat(64);
const token = 'b'.repeat(32);
const html = `<div><img src="/assets/${digest}.png"><img src='/assets/${digest}.svg'><img src=/assets/${digest}.webp></div>`;
try {
  globalThis.isTauri = true;
  const workspace = displayAssetHtml(html);
  assert.ok(workspace.includes(`src="http://math-assets.localhost/workspace/${digest}.png"`));
  assert.ok(workspace.includes(`src='http://math-assets.localhost/workspace/${digest}.svg'`));
  assert.ok(workspace.includes(`src=http://math-assets.localhost/workspace/${digest}.webp`));
  assert.equal(displayAssetHtml(`<img src="/assets/${digest}.jpg"><img src="/assets/${digest}.gif">`).match(/math-assets\.localhost\/workspace\//g)?.length, 2);
  assert.equal(displayAssetHtml(html, token), workspace.replaceAll('/workspace/', `/preview/${token}/`));
  const attributed = `<img alt="a > b; src='/assets/${digest}.png'" SRC="/assets/${digest}.svg">`;
  assert.equal(displayAssetHtml(attributed), `<img alt="a > b; src='/assets/${digest}.png'" SRC="http://math-assets.localhost/workspace/${digest}.svg">`, 'Only the real source attribute changes, including quoted greater-than signs');
  for (const source of [
    `/assets/../${digest}.png`, `/assets/${digest}.png?path=x`, '/assets/photo.png',
    `https://example.invalid/assets/${digest}.png`, `/assets/${digest}.exe`,
  ]) assert.equal(displayAssetHtml(`<img src="${source}">`), `<img src="${source}">`);
  assert.equal(displayAssetHtml(`<p>/assets/${digest}.png</p><div data-src="/assets/${digest}.png"></div>`), `<p>/assets/${digest}.png</p><div data-src="/assets/${digest}.png"></div>`);
  assert.equal(displayAssetHtml(html, '../outside'), html, 'Invalid preview tokens must not select workspace assets');
  const record = { stem_html: html, pages: [{ html }] };
  const before = JSON.stringify(record);
  displayAssetHtml(record.stem_html, token);
  assert.equal(JSON.stringify(record), before);
  globalThis.isTauri = false;
  assert.equal(displayAssetHtml(html, token), html, 'Legacy browser asset references stay unchanged');
  console.log('PASS desktop workspace / incoming preview image URLs and logical source preservation');
} finally {
  globalThis.isTauri = previousMarker;
}
