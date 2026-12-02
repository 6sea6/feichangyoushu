const managedAsset = /^\/assets\/([a-f0-9]{64}\.(?:png|webp|svg|jpg|gif))$/;

export function previewAssetBase(previewId?: string): string {
  if (previewId === undefined) return 'http://math-assets.localhost/workspace/';
  return /^[a-f0-9]{32}$/.test(previewId) ? `http://math-assets.localhost/preview/${previewId}/` : '';
}

export function displayAssetSource(source: string, base: string): string {
  const match = base && managedAsset.exec(source);
  return match ? base + match[1] : source;
}
