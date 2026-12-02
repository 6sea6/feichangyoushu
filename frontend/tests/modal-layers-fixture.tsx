import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Modal } from '../src/Modal';

function Layers() {
  const [lower, setLower] = useState(true);
  const [upper, setUpper] = useState(false);
  return <>
    {lower && <Modal title="底层" onClose={() => setLower(false)}>
      <button onClick={() => setUpper(true)}>打开上层</button>
    </Modal>}
    {upper && <Modal title="上层" onClose={() => setUpper(false)}>
      <button onClick={() => setLower(false)}>卸载底层</button>
    </Modal>}
  </>;
}
document.body.style.overflow = 'scroll';
createRoot(document.getElementById('root')!).render(<Layers/>);
