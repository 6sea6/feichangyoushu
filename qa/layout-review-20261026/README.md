# 制作端布局复核验收

此目录保留前一阶段机器门禁的历史证据。2026-10-27 已按用户要求恢复 AI 逐页成果验收、普通导出不强制布局检查；当前验证见 [AI 验收流程记录](../ai-layout-review-20261027/README.md)。本目录 pipeline.py 已同步当前普通导出预期，既有结果文件未重新计为本轮证据。

本轮修改公共课堂 HTML 排版及制作 Skill，不重做历史题库，不制作安装包。合成数据、导入工作区和输出均在本目录；池塘题从用户开发库只读提取后，在独立目录预览。外部原 HTML 与原题 payload 哈希已复核不变。

## 原因与处理

- 原算法只沿原横坐标向下避让；共享 Skill 检查器又把整个通栏 `.qtext` 当作文字障碍，造成右侧空白无法利用及误报。现按实际文字行、公式和内容矩形检查，并搜索横向安全空白。
- 池塘题以公共 320px 图高自动排到右侧，通过三种视口，不保存专用坐标。实图见 `feedback-pond-verified.png`。
- 合成拥挤题的完整正文实际超过底部安全区，属于真实容量不足。按完整步骤拆为三页，第三页重复必要上下文并保存确认的 placement/layout_revision；普通题保持自动。失败截图在 `failed-final/`，通过后的末页见 `reviewed-continuation-verified.png`。

## 结果与复现

- `node --test qa/layout-review-20261026/geometry.test.cjs`：安全空白、真实文字/控件遮挡、共享 audit 误报与更换身份后一致性通过。
- `.build/test-layout-review.ps1`：核心报告绑定和完整续页覆盖、课堂适配及原素材回归通过，日志在 `.build/layout-review-tests.log`。
- `python -X utf8 qa/layout-review-20261026/pipeline.py`：实际 Rust build/preview/import/export 闭环；拒绝失败、过期和缺续页的报告，保留已有目标；最终包通过后导入再导出保持分页与位置。详见 `pipeline-result.json`。此脚本可覆盖本目录测试成果。
- `node qa/layout-review-20261026/browser.test.cjs`：实际 HTML 中 320px 图高、右侧位置、拖动后窗口变化、保存到独立文件、干净上下文重开、笔迹、复位及其他页修改保留通过。详见 `browser-result.json`。
- DOCX 语义核对确认八个步骤各一次，重复上下文合并；外部原稿和题目不变，见 `integrity-result.json`。本轮没有把 XML 核对作为 Word 排版视觉验收。

未做全题库导出或教室触控实机验收。PDF/Word 排版和未变素材审批不扩大复验；最终发布数据包仍须按 Skill 完成本次资料的原有成果验收。
