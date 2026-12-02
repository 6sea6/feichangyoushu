// Navigation is cached independently of projected question cards.
export function createCatalogCache<C>(read: () => Promise<C>) {
  let current: Promise<C> | undefined;
  return {
    catalog() {
      if (!current) {
        const request = read().catch(error => {
          if (current === request) current = undefined;
          throw error;
        });
        current = request;
      }
      return current;
    },
    invalidateCatalog() { current = undefined; },
  };
}
