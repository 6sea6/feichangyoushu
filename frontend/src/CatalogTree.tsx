import {memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore} from 'react';

export type CatalogNode = {
  id: string;
  title?: string;
  number?: string | number;
  kind: 'term' | 'course' | 'chapter' | 'lesson' | 'source' | 'topic' | 'section' | 'question';
  question_ids: number[];
  children: CatalogNode[];
  question_id?: number;
};

export function CatalogCheck({total, pickedCount, onChange, label}: {
  total: number;
  pickedCount: number;
  onChange: () => void;
  label: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (input.current) input.current.indeterminate = pickedCount > 0 && pickedCount < total;
  }, [pickedCount, total]);
  return <input ref={input} type="checkbox" aria-label={label}
    checked={total > 0 && pickedCount === total} disabled={!total} onChange={onChange}/>;
}

type TreeSelection = {
  picked: ReadonlySet<number>;
  selected: ReadonlySet<number>;
  activeId?: string;
};
type Row = {pickedCount: number; inBasket: boolean; active: boolean};
const emptyRow: Row = {pickedCount: 0, inBasket: false, active: false};

function changedIds(previous: ReadonlySet<number>, next: ReadonlySet<number>, visit: (id: number, added: boolean) => void) {
  if (previous === next) return;
  for (const id of previous) if (!next.has(id)) visit(id, false);
  for (const id of next) if (!previous.has(id)) visit(id, true);
}

function createCatalogRows(sources: CatalogNode[]) {
  const containing = new Map<number, string[]>();
  const leaves = new Map<number, string[]>();
  function index(map: Map<number, string[]>, questionId: number, nodeId: string) {
    const ids = map.get(questionId);
    if (ids) ids.push(nodeId);
    else map.set(questionId, [nodeId]);
  }
  function visit(node: CatalogNode) {
    for (const id of node.question_ids) index(containing, id, node.id);
    if (node.question_id !== undefined) index(leaves, node.question_id, node.id);
    node.children.forEach(visit);
  }
  sources.forEach(visit);
  const rows = new Map<string, Row>();
  const read = (id: string) => rows.get(id) ?? emptyRow;
  const listeners = new Map<string, Set<() => void>>();
  let previous: TreeSelection = {picked: new Set(), selected: new Set()};

  return {
    read,
    subscribe(id: string, listener: () => void) {
      const group = listeners.get(id) ?? new Set();
      listeners.set(id, group);
      group.add(listener);
      return () => {
        group.delete(listener);
        if (!group.size) listeners.delete(id);
      };
    },
    update(next: TreeSelection) {
      const touched = new Set<string>();
      const change = (id: string, patch: Partial<Row>) => {
        rows.set(id, {...read(id), ...patch});
        touched.add(id);
      };
      changedIds(previous.picked, next.picked, (id, added) => {
        for (const nodeId of containing.get(id) ?? []) {
          change(nodeId, {pickedCount: read(nodeId).pickedCount + (added ? 1 : -1)});
        }
      });
      changedIds(previous.selected, next.selected, (id, added) => {
        for (const nodeId of leaves.get(id) ?? []) change(nodeId, {inBasket: added});
      });
      if (previous.activeId !== next.activeId) {
        if (previous.activeId) change(previous.activeId, {active: false});
        if (next.activeId) change(next.activeId, {active: true});
      }
      previous = next;
      for (const id of touched) listeners.get(id)?.forEach(listener => listener());
    },
  };
}

type BranchProps = {
  node: CatalogNode;
  rows: ReturnType<typeof createCatalogRows>;
  expanded: Map<string, boolean>;
  toggle: (ids: number[]) => void;
  activate: (node: CatalogNode) => void;
};
const CatalogBranch = memo(function Branch({node, rows, expanded, toggle, activate}: BranchProps) {
  const subscribe = useCallback((listen: () => void) => rows.subscribe(node.id, listen), [rows, node.id]);
  const read = useCallback(() => rows.read(node.id), [rows, node.id]);
  const {pickedCount, inBasket, active} = useSyncExternalStore(subscribe, read);
  const [isOpen, setOpen] = useState(() => expanded.get(node.id) ?? (node.kind === 'term' || node.kind === 'course'));
  const children = node.children.length === 1 && node.children[0].kind === 'source'
    ? node.children[0].children : node.children;
  const row = <>
    <CatalogCheck total={node.question_ids.length} pickedCount={pickedCount}
      onChange={() => toggle(node.question_ids)} label={`选择${node.kind === 'question' ? node.question_id : node.title}`}/>
    <button className={active ? 'catalog-node-title active' : 'catalog-node-title'}
      onClick={() => activate(node)}>{node.kind === 'question' ? `题 ${node.number ?? node.question_id}` : node.title}</button>
    <small>{node.question_ids.length} 题</small>
    {inBasket && <small className="catalog-in-basket">已在题篮</small>}
  </>;
  if (!children.length) return <div className="catalog-node-row catalog-leaf" data-node-id={node.id}>{row}</div>;
  return <details className="catalog-branch" data-node-id={node.id} open={isOpen} onToggle={event => {
    const details = event.currentTarget;
    if (event.target !== details || details.open === isOpen) return;
    expanded.set(node.id, details.open);
    setOpen(details.open);
  }}>
    <summary><span className="catalog-node-row">{row}</span></summary>
    {isOpen && <div className="catalog-children">{children.map(child =>
      <CatalogBranch key={child.id} node={child} rows={rows} expanded={expanded} toggle={toggle} activate={activate}/>
    )}</div>}
  </details>;
});

type TreeProps = TreeSelection & Pick<BranchProps, 'toggle' | 'activate'> & {sources: CatalogNode[]};
export const CatalogTree = memo(function CatalogTree({sources, picked, selected, activeId, toggle, activate}: TreeProps) {
  const rows = useMemo(() => createCatalogRows(sources), [sources]);
  const expanded = useRef(new Map<string, boolean>());
  useLayoutEffect(() => rows.update({picked, selected, activeId}), [rows, picked, selected, activeId]);
  const branches = useMemo(() => sources.map(node =>
    <CatalogBranch key={node.id} node={node} rows={rows} expanded={expanded.current} toggle={toggle} activate={activate}/>
  ), [sources, rows, toggle, activate]);
  return <aside className="panel catalog-tree" aria-label="原资料目录树">{branches}</aside>;
});
