import { isTauri } from '@tauri-apps/api/core';

const managedAsset = /^\/assets\/([a-f0-9]{64}\.(?:png|webp|svg|jpg|gif))$/;

/** Convert only the displayed HTML. Stored question fields keep their logical asset references. */
export function displayAssetHtml(html: string, previewId?: string): string {
  if (!isTauri()) return html;
  if (previewId !== undefined && !/^[a-f0-9]{32}$/.test(previewId)) return html;
  const scope = previewId === undefined ? 'workspace' : `preview/${previewId}`;
  return html.replace(/<img\b(?:[^>"']|"[^"]*"|'[^']*')*>/gi, tag => tag.replace(
    /(\s+)([^\s"'<>/=]+)(\s*=\s*)(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))/g,
    (attribute, space: string, name: string, equals: string, doubleQuoted?: string, singleQuoted?: string, unquoted?: string) => {
      if (name.toLowerCase() !== 'src') return attribute;
      const value = doubleQuoted ?? singleQuoted ?? unquoted ?? '';
      const match = managedAsset.exec(value);
      if (!match) return attribute;
      const quote = doubleQuoted !== undefined ? '"' : singleQuoted !== undefined ? "'" : '';
      return `${space}${name}${equals}${quote}http://math-assets.localhost/${scope}/${match[1]}${quote}`;
    },
  ));
}
