import assert from 'node:assert/strict';
import {readFileSync, readdirSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {runInNewContext} from 'node:vm';
import test from 'node:test';
import ts from 'typescript';

const desktop = new URL('../../crates/desktop/src/', import.meta.url);
const servicePath = fileURLToPath(new URL('../src/service.ts', import.meta.url));
const camel = key => key.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase());

function publicParams(signature) {
  // Split Rust arguments only at the top level, including nested State<'_, Arc<T>> and Map<K,V>.
  const parts = [];
  let depth = 0, start = 0;
  for (let i = 0; i <= signature.length; i++) {
    const char = signature[i];
    if (char === '<') depth++;
    else if (char === '>') depth--;
    else if ((char === ',' && depth === 0) || i === signature.length) {
      const part = signature.slice(start, i).trim();
      if (part) {
        const field = /^(\w+)\s*:\s*([\s\S]+)$/.exec(part);
        assert.ok(field, 'Unrecognized argument: ' + part);
        if (!/^tauri::(?:WebviewWindow\b|AppHandle\b|State\s*<)/.test(field[2])) {
          parts.push([camel(field[1]), field[2].replace(/\s+/g, '')]);
        }
      }
      start = i + 1;
    }
  }
  return parts;
}

function rustContract() {
  const lib = readFileSync(new URL('lib.rs', desktop), 'utf8');
  const handlers = /generate_handler!\s*\[([^\]]+)\]/.exec(lib)[1].split(',').map(s => s.trim()).filter(Boolean);
  const functions = new Map();
  for (const filename of readdirSync(desktop).filter(f => f.endsWith('.rs'))) {
    const source = readFileSync(new URL(filename, desktop), 'utf8');
    const module = filename === 'lib.rs' ? '' : filename.slice(0, -3) + '::';
    const macros = new Map();
    for (const match of source.matchAll(/#\[tauri::command\]\s*(?:pub\(crate\)\s+)?(?:async\s+)?fn\s+(\$?\w+)\s*\(([^)]*)\)\s*->\s*Result\s*<\s*([\w:<>]+|\(\))/g)) {
      const definition = {params: publicParams(match[2]), result: match[3]};
      if (match[1].startsWith('$')) {
        const preceding = source.slice(0, match.index);
        const macro = [...preceding.matchAll(/macro_rules!\s+(\w+)/g)].at(-1)[1];
        macros.set(macro, definition);
      } else {
        functions.set(module + match[1], definition);
      }
    }
    for (const [name, definition] of macros) {
      for (const match of source.matchAll(new RegExp('\\b' + name + '!\\s*\\(\\s*(\\w+)\\s*,', 'g'))) {
        functions.set(module + match[1], definition);
      }
    }
  }
  return new Map(handlers.map(path => {
    assert.ok(functions.has(path), 'Missing Rust signature for registered handler ' + path);
    return [path.split('::').at(-1), functions.get(path)];
  }));
}

function frontendTypes() {
  const configPath = fileURLToPath(new URL('../tsconfig.json', import.meta.url));
  const config = ts.readConfigFile(configPath, ts.sys.readFile);
  const {options} = ts.parseJsonConfigFileContent(config.config, ts.sys, fileURLToPath(new URL('../', import.meta.url)));
  const program = ts.createProgram([servicePath], options);
  const source = program.getSourceFile(servicePath);
  const checker = program.getTypeChecker();
  const commands = checker.getExportsOfModule(checker.getSymbolAtLocation(source)).find(symbol => symbol.name === 'commands');
  return {checker, type: checker.getTypeOfSymbolAtLocation(commands, source), source};
}

function fixtureClient(source) {
  const js = ts.transpileModule(source.text, {compilerOptions: {target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS}}).outputText;
  const calls = [];
  const invoke = async (name, args) => {
    calls.push([name, args]);
    if (name === 'workspace_session') return 'fixture';
    if (name === 'backup_restore_apply') return {workspace_session: 'fixture'};
    if (name === 'questions_batch_tag') return {changed_ids:[1]};
    if (name === 'export_start') return null;
    return {id: 1};
  };
  const scope = {exports: {}, window: new EventTarget(), Event, CustomEvent,
    require: module => {
      if (module === '@tauri-apps/api/core') return {invoke, isTauri: () => true};
      if (module === '@tauri-apps/api/event') return {listen: () => {}};
      throw new Error('Unexpected service dependency ' + module);
    }};
  runInNewContext(js, scope);
  return {calls, ...scope.exports};
}

test('all registered Rust commands match frontend method names, argument types, workspace sessions and IPC payloads', async () => {
  const rust = rustContract();
  const {checker, type, source} = frontendTypes();
  const {calls, commands, commandMetadata} = fixtureClient(source);
  assert.deepEqual(Object.keys(commands).sort(), [...rust.keys()].sort());
  assert.deepEqual(type.getProperties().map(symbol => symbol.name).sort(), [...rust.keys()].sort());
  const coreSource = file => readFileSync(new URL('../../crates/core/src/' + file, import.meta.url), 'utf8');
  const editFields = /let allowed = \[([^\]]+)\]/.exec(coreSource('question_edit.rs'))[1];
  const filterFields = /pub struct QuestionFilter\s*\{([^}]+)\}/.exec(coreSource('projection.rs'))[1];
  const nestedFields = {
    changes: [...editFields.matchAll(/"(\w+)"/g)].map(match => match[1]).sort(),
    filter: [...filterFields.matchAll(/pub\s+(\w+)\s*:/g)].map(match => match[1]).sort(),
  };
  function structFields(type, file) {
    const body = coreSource(file).split('pub struct ' + type + ' {')[1].split('\n}')[0];
    return [...body.matchAll(/pub\s+(\w+)\s*:/g)].map(m=>m[1]).sort();
  }
  const nestedTypes = Object.fromEntries([
    ['TaxonomyTerm','taxonomy.rs'], ['LookupRequest','taxonomy_workflow.rs'], ['BatchTagRequest','taxonomy_workflow.rs'],
  ].map(([name,file])=>[name,structFields(name,file)]));
  const samples = {
    sidecar: {format:'math-bank-retrieval',version:1,entries:[]}, token:'fixture',
    termId: 'local', term: {id:'local'}, id: 1, ids: [1], expectedRevision: 1, changes: {}, patch: {}, questionId: 1, mistakeId: 1, questionIds: [1], limit: 12,
    status: '', filter: {}, previewId: 'fixture', useIncoming: [], courseId: 'fixture', originalId: 'fixture',
    request: {format: 'pdf', source: {kind: 'catalog', question_ids: [1]}}, outputId: 'a'.repeat(32), dirty: false,
  };
  const primitives = {String: 'string', i64: 'number', bool: 'boolean', 'Vec<i64>': 'number[]', 'Vec<String>': 'string[]'};
  for (const [name, {params, result}] of rust) {
    const userParams = params.filter(([key]) => key !== 'workspaceSession');
    const withSession = userParams.length !== params.length;
    const method = checker.getTypeOfSymbolAtLocation(type.getProperty(name), source);
    const [signature] = method.getCallSignatures();
    const arg = checker.getNonNullableType(checker.getTypeOfSymbolAtLocation(signature.parameters[0], source));
    assert.deepEqual(arg.getProperties().map(symbol => symbol.name).sort(), userParams.map(([key]) => key).sort(), name);
    for (const [key, rustType] of userParams) {
      const prop = arg.getProperty(key);
      const fieldType = checker.getTypeOfSymbolAtLocation(prop, source);
      assert.equal(!!(prop.flags & ts.SymbolFlags.Optional), false, name + '.' + key);
      if (primitives[rustType]) assert.equal(checker.typeToString(fieldType), primitives[rustType], name + '.' + key);
      if (nestedTypes[rustType]) assert.deepEqual(fieldType.getProperties().map(p=>p.name).sort(), nestedTypes[rustType], name + '.' + key);
      if (nestedFields[key]) assert.deepEqual(fieldType.getProperties().map(p => p.name).sort(), nestedFields[key], name + '.' + key);
    }
    const reply = checker.getAwaitedType(signature.getReturnType());
    const nullable = reply.isUnion() && reply.types.some(part => part.flags & ts.TypeFlags.Null);
    assert.equal(nullable, result.startsWith('Option<'), name + ' dialog cancellation');
    assert.equal(!!(reply.flags & ts.TypeFlags.Void), result === '()', name + ' unit result');
    assert.equal(!!(reply.flags & (ts.TypeFlags.Unknown | ts.TypeFlags.Any)), false, name + ' missing result type');
    assert.equal(commandMetadata[name].session, withSession, name + ' session metadata');

    const input = Object.fromEntries(userParams.map(([key]) => {
      assert.ok(Object.hasOwn(samples, key), 'Missing test example for ' + key);
      if (name==='taxonomy_reverse_lookup') return [key, {term_id:'local',keywords:['词项'],example_ids:[1],limit:20}];
      if (name==='questions_batch_tag') return [key, {targets:[{id:1,source_key:'sample',expected_revision:1}],knowledge:{add:['local']}}];
      return [key, name === 'task_cancel' ? 'a'.repeat(32) : samples[key]];
    }));
    await (userParams.length ? commands[name](input) : commands[name]());
    const [sent, args] = calls.at(-1);
    assert.equal(sent, name);
    // Normalize objects across the VM boundary.
    assert.deepEqual(JSON.parse(JSON.stringify(args)), withSession ? {...input, workspaceSession: 'fixture'} : input, name);
  }
});
