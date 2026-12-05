import {fileURLToPath} from 'node:url';
import {chromium} from 'playwright-core';
import {createServer} from 'vite';
import react from '@vitejs/plugin-react';

export function workspaceImage(source) {
  return 'http://math-assets.localhost/workspace/' + source.slice('/assets/'.length);
}

export async function browserPage(t, handlers = {}) {
  const server = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false, plugins: [react()], logLevel: 'error',
    server: {host: '127.0.0.1', port: 0, hmr: false},
  });
  t.after(() => server.close());
  await server.listen();
  const browser = await chromium.launch({channel: 'msedge', headless: true});
  t.after(() => browser.close());
  const page = await browser.newPage();
  const defaults = {
    workspace_session: () => 'fixture',
    retrieval_question: ({id}) => ({id,source_key:'exercise-'+id,expected_revision:1,content_digest:'a'.repeat(64),asset_hashes:{},answer_digest:'b'.repeat(64),scopes:['整题'],profile:null,draft:null,teacher_answer_html:null}),
    curriculum_tree: () => ({nodes:[],revision:1}),
    curriculum_question: ({id}) => ({question_id:id,source_key:'exercise-'+id,question_revision:1,binding_revision:0,lesson_key:'fixture',lesson_revision:0,placements:[],scopes:['整题'],unassigned:true}),
    curriculum_browse: () => ({items:[],message:''}),
    metadata_get: () => ({counts:{}}),
    questions_list: () => ({items:[],total:0,page:1,page_size:16}),
    baskets_list: () => [],
    tasks_list: () => [],
    recommendations_list: () => ({items:[],groups:{},total:0,message:''}),
    unsaved_state: () => null,
  };
  const unexpected = new Set();
  page.on('request', request => {
    const pathname = new URL(request.url()).pathname;
    if (/^\/api(?:\/|$)/.test(pathname)) unexpected.add(request.method() + ' ' + pathname);
  });
  t.after(() => {
    if (unexpected.size) throw new Error('Unexpected backend requests: ' + [...unexpected].join(', '));
  });
  await page.exposeFunction('invokeFixtureCommand', async (command, args) => {
    const handler = handlers[command] ?? defaults[command];
    if (!handler) {
      unexpected.add(command);
      return {error:{message:'Unhandled Tauri command: ' + command}};
    }
    try {
      return {value:await handler(args)};
    } catch (error) {
      return {error:{message:error.message, code:error.code, details:error.details}};
    }
  });
  await page.addInitScript(() => {
    const callbacks = new Map();
    const subscriptions = new Map();
    let nextId = 0;
    window.isTauri = true;
    window.hasFixtureListener = event => [...subscriptions.values()].includes(event);
    window.emitFixtureEvent = (event, payload) => {
      for (const [id, name] of subscriptions) {
        if (name === event) callbacks.get(id)?.({event, id, payload});
      }
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener(event, id) { subscriptions.delete(id); },
    };
    window.__TAURI_INTERNALS__ = {
      metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
      transformCallback(callback) { callbacks.set(++nextId, callback); return nextId; },
      unregisterCallback(id) { callbacks.delete(id); },
      async invoke(command, args = {}) {
        window.calls?.push([command,args]);
        if (command === 'plugin:event|listen') {
          subscriptions.set(args.handler, args.event);
          return args.handler;
        }
        if (command === 'plugin:event|unlisten') {
          subscriptions.delete(args.eventId);
          return;
        }
        if (command === 'plugin:window|is_maximized') return false;
        const local = window.fixtureCommands?.[command];
        if (local) return local(args);
        const reply = await window.invokeFixtureCommand(command, args);
        if (reply.error) throw reply.error;
        return reply.value;
      },
    };
  });
  return {page, url: server.resolvedUrls.local[0]};
}
