const {test}=require('node:test');
const assert=require('node:assert/strict');
const path=require('node:path');
const {createRequire}=require('node:module');
const {buildSync}=createRequire(path.resolve(__dirname,'../../frontend/package.json'))('esbuild');
const bundle=buildSync({entryPoints:[path.resolve(__dirname,'../../frontend/src/desktopTaskState.ts')],bundle:true,write:false,format:'cjs',platform:'node'});
const unit={exports:{}};new Function('module','exports',bundle.outputFiles[0].text)(unit,unit.exports);
const {createTaskPanelState,reduceTaskPanel:reduce}=unit.exports;
const task=(id,status='running',extra={})=>({id,task_id:String(id).padStart(32,'0'),kind:'export',request:{format:'pdf'},status,stage:'排版中',progress:40,can_cancel:status==='running'||status==='queued',...extra});
const output=(n,saved_path=`D:/exports/${n}.pdf`)=>({output_id:String(n).padStart(32,'0'),filename:path.win32.basename(saved_path),saved_path,bytes:100,questions:1});
const event=(state,value)=>reduce(state,{type:'progress',task:value});
const snapshot=(state,tasks,startedAt=state.revision)=>reduce(state,{type:'snapshot',tasks,startedAt});

test('initial reads ignore ended history, including failures from earlier sessions',()=>{
    const state=snapshot(createTaskPanelState(),[task(1,'succeeded'),task(2,'cancelled'),task(3,'failed'),task(4,'queued')]);
    assert.deepEqual(state.tasks.map(t=>t.id),[4]);assert.equal(state.opened,false);
});
test('live updates and terminal UUIDs beat pending snapshots and late events',()=>{
    let state=createTaskPanelState();const startedAt=state.revision;
    state=event(state,task(1,'queued'));state=event(state,task(1,'running',{progress:80}));
    state=snapshot(state,[task(1,'queued',{progress:0})],startedAt);assert.equal(state.tasks[0].progress,80);
    state=reduce(state,{type:'toggle'});state=event(state,task(1,'succeeded'));
    state=snapshot(state,[task(1)],startedAt);state=event(state,task(1));
    assert.equal(state.tasks.length,0);assert.equal(state.opened,false);
    state=event(state,task(1,'running',{task_id:'f'.repeat(32)}));assert.equal(state.tasks.length,1,'Restored numeric IDs must not hide a new UUID');
});
test('current failures survive refreshes until dismissed and cannot reappear',()=>{
    let state=event(createTaskPanelState(),task(1,'failed',{error:{message:'磁盘空间不足'}}));
    state=snapshot(state,[]);assert.equal(state.tasks[0].error.message,'磁盘空间不足');
    state=reduce(state,{type:'dismiss-task',id:task(1).task_id});
    state=snapshot(state,[task(1)]);state=event(state,task(1,'failed'));
    assert.equal(state.tasks.length,0);assert.equal(createTaskPanelState().tasks.length,0);
});
test('latest three outputs are deduplicated by Windows save path, not filename',()=>{
    let state=createTaskPanelState();const original=output(1);
    for(let n=1;n<=4;n++)state=reduce(state,{type:'saved',output:n===1?original:output(n)});
    assert.deepEqual(state.outputs.map(o=>o.output_id),[4,3,2].map(n=>output(n).output_id));
    state=reduce(state,{type:'saved',output:output(5,'d:\\EXPORTS\\4.pdf')});
    assert.deepEqual(state.outputs.map(o=>o.output_id),[5,3,2].map(n=>output(n).output_id));
    state=reduce(state,{type:'saved',output:output(6,'D:/another/4.pdf')});assert.equal(state.outputs.length,3);
    assert.equal(original.saved_path,'D:/exports/1.pdf');assert.equal(state.opened,true);
    for(const item of [...state.outputs])state=reduce(state,{type:'dismiss-output',id:item.output_id});
    assert.equal(state.outputs.length,0);assert.equal(state.opened,false);assert.equal(createTaskPanelState().outputs.length,0);
});
test('clearing ended entries never dismisses active work or critical saves',()=>{
    let state=event(createTaskPanelState(),task(1,'running',{can_cancel:false}));
    state=event(state,task(2,'failed'));state=reduce(state,{type:'saved',output:output(1)});
    state=reduce(state,{type:'dismiss-task',id:task(1).task_id});
    state=reduce(state,{type:'clear-ended'});assert.deepEqual(state.tasks.map(t=>t.id),[1]);assert.equal(state.tasks[0].can_cancel,false);assert.equal(state.outputs.length,0);
    state=event(state,task(1,'cancelled'));assert.equal(state.tasks.length,0);assert.equal(state.opened,false);
});
