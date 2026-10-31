# 答题占位开关与快照下线验收

验收日期：2026-11-01。正常目录和题篮共用公共导出服务，测试全部使用独立题库；正式题库仅执行用户授权的40题维护。没有操作桌面或WPS。WPS PDF由用户手动生成，后台渲染后逐页检查。

## 已实现行为

- 组卷设置标题为“分值、留白与占位”，原快照按钮位置增加“添加答题占位符 ▲”，默认关闭，随题篮保存。切换HTML时禁用并保留值；目录提供同名开关。界面证据：settings.png。
- 正文只保存语义空位。明确答题括号及横线旁的旧▲由共用规则清理；支持跨样式标签、独立MathML括号，以及原转录将答题左括号附在上一公式末尾的边界。数学△ABC、完整公式、坐标、函数括号、编号、图片及歧义符号保留。
- answer_placeholder为严格布尔设置，缺省false。Word/PDF在测量前应用；横线上方、括号内的▲居中且不拉伸，保持空位宽度。参考答案不追加。PDF空位使用固定几何与内部符号，开关不引起基线漂移；Word使用两侧定宽空白与正常字号符号。旧下划线的屏幕相对宽度另外保留，课堂HTML与预览不缩线、不添加▲。
- 制作端course preview可使用--answer-placeholder开启同一打印规则；默认关闭，HTML忽略。参数检查见preview-cli-test.log。
- 快照创建、读取、历史导出入口及桌面命令、权限均移除。旧snapshot导出来源被拒绝，不回退当前题篮。旧快照表和载荷仅用于备份恢复兼容。
- 同步项目打印规则、协议说明和既有制作Skill；未创建新Skill，未修改已有ZIP或素材，未制作安装包。

## 当前题库维护

cleanup-plan-final.json记录1487题中的40题、43处明确占位▲：22处答题括号、21处横线，包含大题填空小问。首轮扫描曾保守报告一处公式末尾括号边界，补齐通用规则后最终扫描无歧义，不按题号或ID特判。

先在workspace-final副本验证，后通过复用批量版本事务的专用维护服务更新当前工作区。该操作只接受由现有正文计算出的清理结果，同步pages、stem_html、plain_text、检索投影和服务管理的版本/时间；保留正文选择状态、答案、审核、原稿证据、课程基线、课堂布局及个人记录。

- 实际更新40题，移除43处▲；其他1447题完全不变。全部非授权字段与副本/基线逐项核对。
- 独立副本和当前题库的重复执行均更新0题，跳过已应用的40题，未生成多余备份、未递增版本；见final-copy-repeat.json、live-repeat.json。
- live-before-cleanup.sqlite3为现有备份服务生成的SQLite一致性主表备份，7张主表与清理前基线完全相同，integrity_check=ok；派生索引由恢复流程重建。baseline.sqlite3另保留含检索投影的完整只读快照。
- 当前题库与独立副本的正文及投影一致，仅更新时间各自对应执行时刻。当前题库的答案、审核、课堂布局、素材、题篮和个人记录保持。

## 最小充分测试

- core-final-tests.log：语义空位、数学反例、跨标签/MathML（含换行空白）、严格设置类型、保存与旧快照来源拒绝、批量版本冲突回滚、审核/布局/来源选择保护。
- core-tests.log：目录/题篮设置、当前正文及草稿导出等回归；learning-tests.log验证题篮/错题事务行为。
- import-test.log：导入正规化正文，同时保留原稿source_pages。
- paths-tests.log、layout-regression-tests.log、print-final-tests.log：普通、authored、编辑后三条路径；学生/教师版；更换题号、ID及文件名；开关前后空位宽度、公式和答案；原有局部图带及分页约束。
- compatibility-tests.log：旧备份中的历史快照主数据可恢复；其创建、读取及导出业务接口不恢复。
- ui-tests.log：真实React组件的离屏测试，覆盖开关保存重开、题篮切换、未保存取消、HTML禁用保值、预览线宽和快照控件移除；不连接真实工作区。
- service-tests.log、desktop-permissions.log、frontend-types.log：接口路由、旧来源拒绝、桌面权限及类型检查通过。skill-validation.log：现有Skill校验通过。

## 正常导出与实际渲染

最终正常导出记录见requests.json、exports-final.log、service-exports/report.json。交付目录包含4份Word、4份原生PDF；用户另保存了4份同名带“(1)”的WPS PDF，这些文件未被重命名或覆盖。

| 来源 | 关闭：原生PDF / WPS | 开启：原生PDF / WPS | 开启的占位数 |
| --- | --- | --- | --- |
| 集中作业目录整卷 | 4 / 4页 | 4 / 4页 | 27 |
| 选择、填空及大题混合题篮 | 1 / 1页 | 1 / 1页 | 5 |

原生PDF共10页、WPS共10页均已逐页实际查看：关闭无占位▲，开启居中、字号正常，横线长度保持，图文、公式、图注和作答区完整。WPS整卷第16、17、18题仍在第2页。DOCX两状态正文除标题及▲外相同，OMML、图片媒体字节及打印宽高一致；原生PDF开关前后所有题图坐标完全一致。课堂HTML不含▲，保留旧线宽。

原生PDF第10题的既有跨页仍保留，WPS第10题完整在第2页；两引擎的分页不强制相同。本次没有验证Microsoft Word。

渲染证据在rendered-final和wps-rendered。wps-verification.json记录用户WPS成果及对应Word的哈希；verification.json汇总实际题库、素材和成果检查。2152个受保护素材、原资料及已有成果/ZIP哈希未变；此前清单中有两个PDF在本轮开始时已不存在，另存于previously_protected_missing_at_start.json。continuousPreview.ts的预览线宽改动单独记录为本次授权源码变更，不作为不可变素材。

## 开发版

开发后端通过migration/run-dev.ps1 -Build -Check增量编译发布；结果见development-build.log。使用根目录启动脚本即可运行更新后的开发程序，无安装包。
