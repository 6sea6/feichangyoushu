# 项目数据包接口

项目位置为 `D:/实验/1`。完整字段与发布边界读项目[数据包协议](D:/实验/1/数据包协议.md)，当前统一入口为 Rust `feichang-math.exe course`，详见[项目CLI说明](D:/实验/1/migration/课程制作CLI.md)。本文件只维护制作适配、入口和兼容事项；图像处理见[图片](workflow.md#图片)，尺寸与排版见项目[打印图片规则](D:/实验/1/打印图片规则.md)。

## 命令入口

使用当前 Rust EXE；本项目开发版本为 `D:/实验/1/dev-runtime/feichang-math.exe`，由根目录启动脚本增量更新，不需要制作安装包。输入、数据和输出路径均为绝对路径：

```text
feichang-math.exe course build --manifest <绝对manifest.json> --assets <绝对assets.json> --output <绝对课程.zip> --revision 1 --require-figure-complexity --require-panel-grid
feichang-math.exe course validate <绝对课程.zip>
feichang-math.exe course preview <绝对课程.zip> --output <绝对成果目录> --formats html docx pdf
feichang-math.exe course import <绝对课程.zip> --data-dir <绝对全新临时题库目录>
```

本 skill 的 `scripts/package.py --project <项目目录> <上述子命令与参数>` 经兼容包装转发 Rust EXE，不能另做协议或引擎。可设置 `MATH_BANK_DESKTOP_EXE` 指向新 EXE；旧相对路径由薄包装解析成绝对路径。覆盖已有成果须明确 `--overwrite`。数学序列化、打印图尺寸、留白、分页及英文句点共用项目导出规则；课堂语义分页、版式和必要位置由制作清单保存。不对题号或样张增加程序专用分支。

构建和导出后，由 AI 按[逐页排版验收](workflow.md#制作端排版复核)实际查看全部目录、题目及续页，修正并确认；普通 HTML 导出不自动运行布局检查，也不要求机器布局报告。

可选辅助命令：`course preview <绝对课程.zip> --output <绝对检查目录> --formats html --check-layout` 输出 layout-report.json 和异常页 PNG，覆盖 1280×720、1366×768、1920×1080；报告包含稳定来源、页面、问题类型、实际矩形、规则摘要与 manifest_digest。失败退出非零，但保留供 AI 查看和修正的 HTML。自动通过不能代替逐页视觉验收。

需要机器报告约束时，可选 `course build ... --require-layout-review <绝对检查目录/layout-report.json>`，核对全部课堂页和三种视口、通过状态、清单摘要和规则摘要；修改相关输入后重新生成报告。该参数不是默认构建或发布要求，省略时仍执行原有包校验和素材批准检查。候选未经 AI 成果验收不能作为交付包。

## 制作清单与发布映射

- 单题标题功能已彻底移除。制作清单和发布 questions[] 不写 title，使用稳定 id、原题号 number 及 pages；不生成平行标题或从正文抽取标题。旧包的单题 title 导入时丢弃。课程、目录、原稿和导出文件名称保留。

- 制作树为 `chapters[].lessons[].sections[].questions[]`；构建为 v2 `math-bank-course`。课程、题目、续页、图形实例与审批素材保持各自稳定 ID。
- 程序“资料导入”页可直接导出当前全部题库为同格式 ZIP。整库包的可选 `source_key`、`current_content` 和单题 `classroom_layout` 用于保留原身份、本地编辑与转录状态；新制作清单不用生成这些字段。整库包须用当前 Rust 导入器，不能交给旧 Python 导入器；字段白名单与安全限制见项目协议。题篮、错题、任务、快照和个人设置不属于资料导出。
- `pages[].html` 和 `pages[].figures` 是唯一语义正文及素材引用。可选 `print_layout` 提供角色、复杂度、复合图行列、重复使用及人工布局提示；旧显式 html/尺寸仍可读，新制作不复制正文、不逐题写默认值。本地正文编辑后不得使用旧打印副本覆盖它。
- `print_layout.figures[]` 的 id 引用本题实例；complexity 为 simple/standard/complex，role 为 diagram/grid/flowchart/composite/option，panel_grid 的 rows/columns 是 1～16 的整数。判读方法及新制作必填要求见[图形标注](workflow.md#图形标注)；详细可选字段与校验见项目协议。
- `question_type` 使用项目题型枚举，优先于栏目推导；保留原栏目名。教师明确题型覆盖与历史自动分类笔记的优先级以项目协议为准，不删除笔记来改变题型。
- 制作 `originals[]` 为 `{id,title,src,lesson_ids}`，src 相对清单目录指向原 PDF；发布替换为原始字节内容地址 file，不携带制作路径。原稿格式、压缩、还原和备份规则由项目协议维护。
- `catalog:{source:{id,title},paths:{栏目ID:路径数组}}` 构建为 course.catalog。节点使用明确 ID 与父路径，前三层 course/chapter/lesson，后续 topic/section；目录对齐操作见[目录对齐](workflow.md#目录对齐与来源切换)。数据路径不直接决定 HTML 点击层级，课时目录呈现见[目录分栏](workflow.md#课堂html目录分栏)。
- 顶层 classroom 构建为 course.classroom，导入保存为 q.classroom_layout。公共参数的字段和默认值见项目协议；显示行为见[课堂 HTML](workflow.md#课堂html题图尺寸与定位)。AI 确认的分页、版式和必要位置通过 pages、pages[].layout、figures[].placement 与 layout_revision 保存，保留稳定身份与语义上下文；不强制所有页面写固定坐标，也不为减少体积限制必要布局。
- 旧 HTML 的 data-print-role/complexity/panel-rows/panel-columns 由编辑清理器保留；新数据以 print_layout.figures 为正式入口。元数据随导入、编辑和备份恢复保留。

## 素材与批准记录

汇总完整题库时仍构建单个v2课程包，不把多个ZIP套进外层ZIP交给使用者。可通过`course.catalog.section_sources`按栏目覆盖默认来源，保留逻辑路径与原有／补充来源；未覆盖栏目沿用默认source。合并时核对跨资料的结构、题目、续页、图实例及素材ID冲突并同步全部引用，原稿课时关联随物理ID映射更新；受管素材字节不变。仅题库发布不得包含题篮、错题、快照及个人设置；在空白程序的“资料导入”一次预览、确认并验证总题数和重复导入。

合并包必须显式保留每题原始稳定 source_key；仅为避免包内 ID 冲突而重命名 questions[].id 时，也不能把稳定身份替换为新的整库 course.id。修改一题后，应在已导入原包的独立副本确认没有批量新增题目；已有本地编辑仍按冲突流程保留。不要用本地数字题号或正文相似度推断身份。

`assets.json` 是记录数组，不是以 ID 为键的对象；由共享 image_review.py 维护候选版本与批准，发布条件见其[审批流程](../../create-touch-math-courseware/references/image-review.md)。不手造批准元数据，不将图片批准混同题库答案审核状态。

批准后，将清单中同一 asset_id 的所有 figure.src 同步到当前 candidate，保留图形实例 ID。构建逐项比较素材字节，不自动替换指向旧候选的引用。包内 src 为受管内容地址；不带绝对路径。静态发布格式、安全 SVG 校验及容器优化的完整约束由项目协议维护。

## 目录、题篮与原稿入口

- `POST /api/packages/preview`先返回真实目录变化树及前后题数，普通题目对照折叠、冲突单列且默认保留本地；预览不写入。响应结构见项目[结构预览协议](D:/实验/1/数据包协议.md#上传预览与结构对照)，确认接口仍为`POST /api/packages/apply`。仅改预览界面不需重新发布ZIP。

- `GET /api/originals/{course_id}/{original_id}` 返回经校验的原 PDF，ETag 为原字节 SHA256；不存在为 404，完整性失败为 409。目录 originals 已提供 download_url。
- `POST /api/catalog/export` 使用 `question_ids:[本地正整数题号]`、`format:"html"|"pdf"|"docx"`，可附 teacher/title，返回 download_url。本地数字题号与制作稳定字符串 ID 不同。
- 当前 Rust 桌面入口以 crates/desktop/src/course_commands.rs、export_service.rs 与 frontend/src/service.ts 为准；上述 HTTP 路由保留作旧版对照，题篮及其他入口同样以真实接口为准，不猜造路径。目录下载名取共同课时/上级，不用题型栏目代替试卷名。
- 制作预览、目录和题篮统一调用 export_questions。课堂入口 export_course_html 的 q.course_layout 是 pages 数组，q.catalog_path 是节点数组；asset_dir 指向受管素材根目录。当前运行时与模板由项目 crates/render/resources/classroom 提供，skill 不复制；backend/course_template 保留作历史外观对照。
- 导出文件隔离保存，下载名不带随机编号。HTML 为离线单文件，按需挂载/解码，最多三个活跃页；不依赖制作机路径。

## 更新与维护

首发可用 revision 1。同一 course.id 的正文、布局或素材发布变化使用更高 revision，并完整保留仍有效的题目与目录。相同版本内容变化会拒绝；相同包重复导入不新增题。未变批准图不重新处理。

import CLI 在载入存储模块前设置独立数据目录。更新冲突按返回结果处理；明确选择采用新版本后，用 `--use-incoming <冲突项key> ...`，例如 `course:course-id:question-id`，不是本地数字题号。默认保留本地编辑；其他更新、备份恢复与缺席题行为读项目协议。

协议或 CLI 改动先修项目统一实现，再更新本引用和薄适配；禁止产生第二种 ZIP。纯排版修正按入口 Skill 的程序修正要求验收，新包发布按[独立题库发布验收](workflow.md#独立题库发布验收)执行。
