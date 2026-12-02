import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('desktop commands bind edits to the workspace, reject stale replies and respect cancellation', async t => {
  const {page, url} = await browserPage(t);
  await page.route('**/blank', route => route.fulfill({contentType:'text/html', body:'<!doctype html>'}));
  await page.goto(url + 'blank');
  const result = await page.evaluate(async () => {
    const {commands} = await import('/src/service.ts');
    const {createTaskPanelState, reduceTaskPanel} = await import('/src/desktopTaskState.ts');
    let finish, update;
    window.fixtureCommands = {
      workspace_session: () => 'old',
      question_get: () => new Promise(resolve => {finish = resolve;}),
      backup_restore_apply: () => ({workspace_session:'new'}),
      question_update: args => {update = args; return {id:3};},
    };
    const read = () => commands.question_get({id:3}).catch(e => e.code);
    const stale = read();
    await commands.backup_restore_apply({previewId:'fixture'});
    finish({});
    const controller = new AbortController();
    const cancelled = commands.question_get({id:3}, controller.signal).catch(e => e.name);
    controller.abort();
    finish({});
    const patch = revision => commands.question_update({id:3, expectedRevision:revision, changes:{notes:'核对'}});
    await patch(2);
    const invalid = await patch(0).catch(e => e.code);
    const task = {id:1, task_id:'fixture', status:'running'};
    const settled = reduceTaskPanel(createTaskPanelState(), {type:'progress',task:{...task,status:'succeeded'}});
    const tasks = reduceTaskPanel(settled,{type:'snapshot',startedAt:0,tasks:[task]}).tasks;
    return {stale:await stale, cancelled:await cancelled, invalid, update, tasks};
  });
  assert.deepEqual(result, {stale:'workspace_session_changed', cancelled:'AbortError', invalid:'invalid_input',
    update:{id:3,expectedRevision:2,workspaceSession:'new',changes:{notes:'核对'}},tasks:[]});
});
