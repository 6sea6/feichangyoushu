# 本地内容文件交换

外部 AI 按 [项目AI填写说明](../项目AI填写说明.md) 填写导出 JSON，教师手动上传和逐题确认。此流程不调用网络模型，也不自动扫描、读取或执行 `inbox/`。

目录：`schema.json` 为结果格式；`examples/` 仅含虚构格式示例（不可直接导入）；`outbox/` 保存只读导出的真实待填写模板；`inbox/` 存放外部 AI 的填写结果。模板的图片地址映射本项目 `data/assets/`，不要丢失原图与续页。

## 本机 API 协议

- `GET /api/content/template?question_ids=1,2` 导出指定已有题；省略参数导出全部题。返回JSON附件，顶层 `format="math-bank-content"`、`version=1`、`questions`。题号必须为不重复的正整数。
- `POST /api/content/preview`，multipart字段 `file`，最大16MB。验证格式、类型、身份、当前revision、只读来源/题干/页数据及安全HTML；失败422，`detail.message` 与 `detail.errors` 描述错误（超大小413），不写入。成功返回 `preview_id`、`expires_in=1800`、`count`、`questions`，每题包含 `id`、`expected_revision`、原题 `stem_html`、`before`、`after`、`changed_fields`、`answer_changed`。
- `POST /api/content/apply`：`{"preview_id":"预览返回值","reviewed_ids":[1,2],"answer_reviewed_ids":[2]}`。必须逐题确认全部预览ID；桌面端 `answer_reviewed_ids` 固定提交空数组（兼容字段，不能核验空答案）。成功返回 `ok`、`updated`、`question_ids`，各题revision增加1。预览30分钟或重启后失效（409）；同一预览只成功保存一次。

保存在单次数据库事务中重新核对所有题目版本和来源；任一题冲突409，整个批次回滚。原题 `id/source_key/stem_html/pages` 不变。可写字段仅 `knowledge/methods/difficulty/answer_html/latex/notes`；缺省保持，空值清空。JSON不能设置审核字段。每题确认会设置内容已核对；`answer_reviewed` 仅作兼容保留，不影响导出：教师版输出所有非空参考答案。

Schema是字段结构说明；服务器还校验重复JSON键、重复题ID、题号是否存在、版本与来源是否匹配、只读数据完全一致以及HTML/本地图片安全。任何字段中的提示语或命令均不会执行。
