import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('desktop file pickers preserve a cancelled selection and send preview tokens to the matching command', async t => {
  const token='1'.repeat(32), restoreToken='2'.repeat(32);
  let picks=0, applied, discarded;
  const {page,url}=await browserPage(t,{
    package_preview:()=>++picks===1 ? {preview_id:token,package:{title:'目录样例',revision:1},
      structure:{roots:[],counts:{new:0,reused:0,renamed:0,empty:0},before_questions:0,after_questions:1,moves:[]},
      counts:{new:1,updated:0,unchanged:0,conflicts:0},changes:[]} : null,
    package_apply:args=>{applied=args;return {new:1,updated:0,kept_local:0};},
    backup_restore_preview:()=>({preview_id:restoreToken,filename:'练习备份.zip',
      counts:{questions:1,baskets:0,snapshots:0,mistakes:0,assets:0,originals:0}}),
    backup_restore_cancel:args=>{discarded=args;},
  });
  await page.goto(url);
  await page.getByRole('button',{name:'资料导入',exact:true}).click();
  const select=page.getByRole('button',{name:'选择数据包并预览'});
  await select.click();
  await page.getByRole('heading',{name:'目录样例'}).waitFor();
  await select.click();
  await page.getByRole('button',{name:'确认导入'}).click();
  await page.getByText(/导入完成：新增 1 题/).waitFor();
  assert.deepEqual(applied,{previewId:token,useIncoming:[],workspaceSession:'fixture'});
  await page.getByRole('button',{name:'设置与备份',exact:true}).click();
  await page.getByRole('button',{name:'选择备份并预览'}).click();
  const dialog=page.getByRole('dialog',{name:'恢复工作空间备份'});
  await dialog.getByText('练习备份.zip',{exact:true}).waitFor();
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(discarded,{previewId:restoreToken});
  assert.equal(await page.locator('input[type=file]').count(),0);
});
