# Word 公共分页规则修复验收

最终验收日期：2026-11-01。验证使用独立题库 `workspace`，通过正常目录和题篮的 `Workspace.export_input → ExportService.export_downloads` 服务生成，未操作桌面或 WPS。最终 WPS PDF 由用户手动导出，随后后台转为 PNG 并逐页查看。

## 根因证据

用户原 Word 经 WPS 渲染为 5 页，第 2 页第 15 题后约有 153mm 正文空间；第 16 题实际约占 50mm，却被移至第 3 页。程序原生 PDF 为 4 页。

单因素诊断位于 `D:/实验/1/.build/q16-pagination-probe-20261031`，清单另存为本目录 `diagnostic-manifest.json`：

| 诊断 | 唯一改动 | 用户 WPS 实际结果 |
| --- | --- | --- |
| A | 取消第 16 题首个完整正文段的 keepNext | 第 16 题回到第 2 页；仍有同源的后续过度绑定 |
| B | 取消内层图片段的 keepNext | 第 2 页位图与原文件相同，第 16 题仍在第 3 页 |
| C | 展开内层图片表格，保留其他属性 | 第 2 页位图与原文件相同，第 16 题仍在第 3 页 |

这定位了公共 Word 输出中过度叠加“与下段同页”的触发条件。图片尺寸、普通嵌套表格和强制分页均不是这次问题的根因；未据此推断 WPS 内部实现。

## 公共修复

`crates/render/src/docx.rs` 将题首间距与分页绑定分开：普通完整题干不再自动绑定后段，仍保留孤行控制；结构性的选项、计算标题继续衔接对应内容。计算及选项行已有 cantSplit 保护时，去掉行内重复的正文、公式和答题空行 keepNext 链。可跨页图文布局仅用末段衔接作答区，避免整段文字被连锁绑定。

内部 XML 状态增加 atomic_cell；未增加数据包字段或用户设置。未添加按题号、ID、文件名或题目内容识别的专用分支。打印规则及现有制作 Skill 的 workflow.md 同步更新，未创建新 Skill。

## 最小充分验证

- 31 个定向测试全部通过：pagination_links 3、reading_layout 4、table_captions 7、structured_document 3、figure_reuse 2、page_fit 4、short_question_flow 8。覆盖普通/旁排长正文、计算答题空间、图注、长表、页尾、局部图带及更换身份后的行为；见 tests.log、page-boundary-tests.log。
- 正常目录和题篮导出服务测试 1 个通过，生成两份 Word 和两份原生 PDF；见 exports.log、requests.json、service-exports/report.json。
- 原生 PDF：目录 4 页、题篮 2 页，全部 6 页实际渲染检查通过。目录逐页文字与所有题图坐标和修复前原生 PDF 一致。
- 用户 WPS PDF：目录 4 页、题篮 2 页，全部 6 页实际查看。目录第 2 页已包含第 16、17、18 题；第 15 题后的异常空白消除。第 19 题在第 3 页，第 23 题自然跨第 3/4 页，第 25 题和组合图在第 4 页完整显示。题篮第 5 题按完整小问跨页，图与图注相随，无新增仅页码页、覆盖、裁切或内容缺失。答题区的既定留白保留。
- DOCX 正文顺序、OMML 公式、9 幅图片的媒体字节及打印宽高一致；30 行作答留白的数量和 5.5mm 行高一致。
- 当前题库 1487 条记录及全部 12 张表与一致性快照完全相同；2155 个受保护文件哈希未变，含批准素材、原资料、用户已有成果及 ZIP。见 verification.json。
- 开发后端重新编译并发布成功，PendingRestart=False，未生成安装包；见 development-build.log。

## 成果与边界

最终成果在 `交付`：目录/题篮 Word、原生 PDF，以及用户提供的 `目录-WPS.pdf`、`题篮-WPS.pdf`。实际 WPS 渲染页在 `wps-rendered`，原生渲染页在 `rendered`；修复前第 2 页为 `wps-rendered/before-2.png`。wps-verification.json 保存本次逐页检查结论及成果哈希。

本轮验证的是当前原生 PDF 引擎与用户 WPS 的实际结果，未验证 Microsoft Word。未修改题库、素材、课堂 HTML 或已有 ZIP；未覆盖用户 `D:/实验/wen/目前` 下的原 Word/PDF。
