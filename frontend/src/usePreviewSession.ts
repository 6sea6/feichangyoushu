import {useEffect, useMemo} from 'react';

type CancelPreview = (args:{previewId:string})=>Promise<void>;

/** Each request owns its result only while its generation is current. */
export function createPreviewSession(cancelToken: (token: string) => void) {
  let generation = 0;
  let active: string | null = null;

  function release() {
    if (active !== null) cancelToken(active);
    active = null;
  }

  return {
    begin: () => ++generation,
    current: (request: number) => request === generation,
    accept(request: number, token: string | undefined) {
      if (!token) return false;
      if (request !== generation) {
        if (token !== active) cancelToken(token);
        return false;
      }
      if (token !== active) release();
      active = token;
      return true;
    },
    consume() { active = null; },
    release,
    dispose() { generation++; release(); },
  };
}

export function usePreviewSession(cancel: CancelPreview) {
  const session = useMemo(() => createPreviewSession(previewId => {
    // The desktop may already have expired a discarded token.
    void cancel({previewId}).catch(() => {});
  }), [cancel]);
  useEffect(() => () => session.dispose(), [session]);
  return session;
}
