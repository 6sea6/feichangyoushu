# 已知打印问题修复与实排验收

日期：2026-12-04。范围限定于三项打印问题及对应测试、规则说明，未改推荐、检索、答案审核、课程协议或其他 Stage 1/2 业务。

## 交付结论

三项问题均已修复。最终默认 `cargo test --workspace --locked --offline`（没有 `--lib --tests` 限制）共 **627 passed、0 failed、15 ignored**，71 个测试结果汇总，包含 examples 编译及 doc-tests。15 项均为任务前已有的显式外部探针/隔离维护测试，没有新增 ignore。

真实字体页尾测试同时触达 spacing 与 scaled，验证了最终图片几何和两种测量预算下的分页恢复。Q500 C 选项在真实 DOCX 中从 **4.3669 × 2.6005 mm** 恢复为 **28.9000 × 17.2101 mm**。已通过正常 ExportInput/ExportService 导出学生/教师 DOCX、原生 PDF、课堂 HTML，并使用本机隐藏 WPS 转换两份 DOCX；最终 WPS 3 页及原生 PDF 3 页均逐页渲染并亲自查看。

## 1. 三项根因及公共修复

### 1.1 structured_input 示例编译

`crates/render/src/model.rs` 的 `Table` 已有 `caption: Option<Vec<Inline>>`。Serde 的 default 只影响反序列化，不能补全 Rust 结构体字面量。示例三个数据/选项/计算表构造漏填新字段。

在 `crates/render/examples/structured_input.rs:51/70/82` 分别补 `caption: None`，保持示例原有无表题含义。不删除示例、不改变 Table 契约。最终默认工作区测试已编译全部 examples。

### 1.2 页尾字体测试只命中一条路径

任务前原测试复现：`page_fit_native_fonts_reach_both_outputs` 实得 1、预期 2。检查真实字体和详细页尾试排记录后确认，是夹具范围失效，未发现需要改变生产页尾算法的缺陷。

原测试只扫前置图高度 160–225 mm；在当前原生字体和公共排版规则下，1/4 mm 步进诊断发现 155 mm 已可仅收紧间距，159.5 mm 开始需要缩图。因此原下界已经越过 spacing 窗口。没有修改 `fit_print_pages`、恢复阈值、字体测量或页尾平衡算法。

改为两个明确且可重复的通用物理夹具，并保留 `outputs.len() == 2`：

| 前置图高度 | 实际路径 | 间距收紧 | 图缩放 | 原分页预算 Word/PDF | 恢复后目标结束页 |
| --- | --- | --- | --- | --- | --- |
| 157 mm | spacing | 10% | 100% | [2, 1] | [1, 1] |
| 160 mm | scaled | 20% | 98% | [2, 1] | [1, 1] |

新增断言验证：每份夹具命中预定路径；有 accepted trial；前置图 blocks 完全不变；行内两图像素字节不变；宽高确实按报告倍率改变（spacing 为原尺寸）；页面恢复确实发生。不是只相信 report 名称，更没有删除/忽略/放宽为至少一类。

### 1.3 混合 SVG/位图选项过小，以及随后的清晰度复核

根因在 `crates/core/src/print_rules/figure_size.rs::prepare_auto_sizes`。旧规则使用组内最大源图长边作为所有图的统一像素分母，这把 SVG 视口单位与不同采样分辨率的位图像素当成了可比较的物理单位。同样的问题也会出现在两张分辨率不同的位图之间，并非仅 SVG 格式。

真实只读样例固有尺寸：A 1178×846，B 1119×994，C SVG 178×106，D 1177×865。旧公式：`宽 = 自身像素宽 × 复杂度参考长边 / 全组最大像素长边`，四图再统一乘 0.85。C 因此变成 `178 × 34 / 1178 × 0.85 = 4.3669 mm`。修复前正常导出和页面图均复现该结果。

新规则：对每个自动选项图，以其**自身最长边**映射到用途/复杂度规定的物理参考长度，保留自身宽高比。等价公式：`宽 = 自身宽 / 自身最长边 × 参考长边`。四图 0.85 因子、4/2/1 列、纸面界限、人工确认宽度、复用实例、未知尺寸回退、复杂度取值均延用。既不按 SVG 扩大，也不按分辨率门槛猜复杂度，更无题号、素材哈希或文件名分支。

| 选项 | 修复前宽×高 mm | 最终宽×高 mm |
| --- | --- | --- |
| A | 28.9000 × 20.7550 | 28.9000 × 20.7550 |
| B | 27.4525 × 24.3859 | 28.9000 × 25.6717 |
| C | 4.3669 × 2.6005 | 28.9000 × 17.2101 |
| D | 28.8754 × 21.2211 | 28.9000 × 21.2392 |

首轮 WPS 看图又暴露了低视口 SVG 的位图回退模糊：DOCX 使用的 PNG 原来按 SVG 视口原尺寸生成，例如 40×30 像素直接铺到约29 mm。为完成“清晰可读”验收，新增打印专用 `svg_to_print_png`，仅由桌面打印素材适配器使用：最长边至少2048像素，使用整数放大倍率准确保留固有宽高比，最长边最多4096像素并受原有16Mi像素上限约束；安全 SVG 解析/字体校验继续复用，原素材不修改。普通 `svg_to_png` 预览接口保持原尺寸契约，原生 PDF 继续矢量，课堂继续原 SVG。Q500 派生 DOCX 位图为2136×1272；不是改写受管 SVG。

语义边界：无法仅凭像素数推断多个独立素材的真实相对物理比例。题意确实依赖比例时，需已有人工确认的 `width_mm`；自动规则不能把采样密度误当比例证据。低分辨率原始位图本身的锯齿不会靠此修复凭空消失；不重采样批准位图。

## 2. 自动化回归与命令

全部命令从 D 盘隔离环境启动：

```powershell
$env:TEMP='D:\Lab\1\qa\tmp_print_fix'
$env:TMP=$env:TEMP
$env:CARGO_HOME='D:\Lab\1\qa\tmp_print_fix\cargo-home'
$env:npm_config_cache='D:\Lab\1\qa\tmp_print_fix\npm-cache'
$env:PYTHONUTF8='1'
. ./migration/gnu-workspace.ps1
Invoke-GnuWorkspace -ProjectRoot 'D:\Lab\1' -Action { <cargo 命令> }
```

Cargo registry 从已有缓存只读复制至 D 盘；复用 `.build/cargo-gnu`，未新增依赖或改 lockfile。所有测试库、脚本、输出及图片位于隔离目录。

| 实际命令/阶段 | 结果 |
| --- | --- |
| `cargo test -p math-bank-desktop page_fit_native_fonts_reach_both_outputs --locked --offline -- --nocapture`（修复前） | 如实复现 1 failed：只命中 scaled |
| 同命令，诊断扫描下界临时降到150 mm | 1 passed，定位两条路径真实范围；诊断代码未遗留 |
| `cargo test -p math-bank-core option_group_tests --locked --offline` | 开发中3 passed/1 failed：新毫米预期未计六位有效数字序列化；校正到0.0001 mm容差，最终全量4项均通过 |
| `cargo test -p math-bank-desktop restore_print_tests --locked --offline` | 2 passed，0 failed，5项原有外部探针 ignored |
| `cargo test --workspace --locked --offline`（首轮尺寸修复） | 626 passed，0 failed，15原有 ignored |
| `cargo test --workspace --locked --offline`（含 SVG 高清回退的最终代码） | **627 passed，0 failed，15原有 ignored** |
| `cargo build -p math-bank-desktop --bin feichang-math --locked --offline`（最终） | exit 0 |
| 页尾单测，设置 `MATH_BANK_PAGE_FIT_NATIVE_OUTPUTS` 保存最终两路径输出及详细 report | 1 passed；得到上表10%/100%及20%/98%真实参数 |
| 原有 `inspect_workspace_export_requests --ignored --exact --nocapture` 隔离导出探针（最终） | 1 passed；六份真实输出，普通导出入口，未创建可见窗口 |

运行 standalone 测试 EXE 时需将 `.build/cargo-gnu/debug`（WebView2Loader.dll）及 `C:\mingw64\bin` 加入 PATH；首次未带 loader 路径的调用在启动前返回 -1073741515，补齐后正常运行。没有为此改代码或测试。

关键回归：

- 原 option_group 测试改为验证长边物理基准、三档复杂度和宽高比；人工60 mm仍经既有四图因子成为51 mm；未知回退、重复测量幂等、复用图一致性、非四图/文字选项边界均覆盖。
- 桌面新测 `mixed_vector_raster_options_keep_physical_sizes_and_inputs`：两组 SVG/PNG，尺寸分别为 (40×30,1200×900,80×40,120×240) 与 (400×300,120×90,800×400,600×1200)。改变题目身份、页/图身份、来源、素材文件名和分辨率；经过真实 Assets 测量、公共预处理、Word/PDF 适配及页尾规划后，四图物理长边仍为28.9 mm，各自宽高比保持，组间几何一致；检查输入 JSON、素材字节不变。
- 新测 `svg_print_fallback_has_resolution_independent_of_viewport_without_changing_source`：小视口、典型尺寸、2047边界及4096上界；验证高清回退的上下界和准确宽高比、原 SVG 字节不变、普通预览尺寸不变；恶意外链及超限 SVG 仍被拒绝。
- 没有对测试删除、新增 ignore 或削弱输出数量断言。全量已有课程、备份、Stage 1/2 检索/答案及打印测试同时通过。

## 3. 真实混合样张、WPS 与答案隔离

开发库仅以 SQLite `mode=ro` + `PRAGMA query_only=ON` 读取 Q500、Q501、Q502、Q1613。独立工作区导入这4题的副本及7份批准素材，复用旧 sidecar 的两条记录；只在隔离库将 Q501 经正式 review API 采纳。为生成一份文档，隔离副本仅统一来源目录展示元数据，不修改原题正文、页面正文或批准图。另加入上节两组通用混合图，共6题。

四种答案状态分别为：Q500 待审草稿；Q501 已审核采纳；Q502 无答案；Q1613 原稿正式答案。检索 import 应用2条；review 返回 adopted。旧报告与原 sidecar 均只读。

正常入口：`Workspace::export_input` → `ExportService::export_for_layout_review / export_downloads`，不是另写排版器。请求 `source.kind=catalog`，分别导出 teacher=false/true 的 docx/pdf/html。既有隔离导出探针只负责传入明确路径和请求。

实际转换命令（两个输出目录独立）：

```powershell
migration/convert-word-to-pdf.ps1 -DocumentPath D:\Lab\1\qa\tmp_print_fix\service-exports\student-docx.docx -OutputDirectory D:\Lab\1\qa\tmp_print_fix\wps-final-student
migration/convert-word-to-pdf.ps1 -DocumentPath D:\Lab\1\qa\tmp_print_fix\service-exports\teacher-docx.docx -OutputDirectory D:\Lab\1\qa\tmp_print_fix\wps-final-teacher
```

实际引擎 **WPS Office，KWPS.Application，32位 worker，12.1.0.29690**，执行文件位于 `E:\WPS Office\12.1.0.29690\office6\wps.exe`。COM 自报名称虽为 Microsoft Word，但探针确认实际进程为 WPS；本验收明确不等同 Microsoft Word 实排。源 DOCX readonly 打开，转换前后哈希相等，visible_before/after 均 false，专用应用已退出。

最终逐页看图结果：

- 学生 DOCX/WPS 1页，原生 PDF 1页。Q500 四图同排，C 图清晰且不再缩成小点；标签对齐。两组通用样例尺度一致，SVG 字/线清晰，低分位图的固有锯齿仍可辨认，未伪称其像素变高清。
- 教师 DOCX/WPS 2页，原生 PDF 2页。WPS 第1页含Q500/Q501/Q502，第2页含Q1613与两组通用样例；原生PDF第1页能容纳Q1613，第2页为通用样例。两种引擎分页不同，但均没有图文截断、错乱或标签丢失，不把页数相同当作逐页一致。
- Q500 标准解析前清晰显示 `【AI参考解析（待教师审核）】`；Q501 已采纳解析没有该备注；Q1613 原稿答案/推导没有该备注；Q502不输出答案。
- 对学生 DOCX 所有 XML/rels、课堂 HTML 源码及两种 PDF 文本检查，无 AI 备注、正式“答案：”、解答“解：”等本样张答案内容；学生课堂 HTML 无 answer_html 属性及后台检索字段。教师 DOCX 与两种 PDF 均恰有1个 AI 备注，课堂 HTML 有正确备注。核对批准图片副本7/7字节一致。课堂本轮做源码隔离与素材检查，未重复浏览器布局验收，课堂代码未改。

### 最终产物哈希与引擎记录

以下哈希在按任务要求清理临时 DOCX/PDF/图片之前记录；报告保留证据摘要，不遗留这些临时产物。

**学生版**：WPS 1页，原生PDF 1页，WPS完成 UTC 2026-12-04T10:25:38.7348249Z，公式5个，图片15个。

- `student-docx.docx`：`45c9e97a8ef0a46aa970e11796637da3821782856d5e0bcb2cf275d5bfc4388f`
- `student-pdf.pdf`：`00d04862be2a5c76fa597102a2917ad95e89be9de97feb6b11f921dfff1910c9`
- `student-html.html`：`d91b0176f867fa558f7443c51ab49882321174f615c987fcdadd9ed0c28a217c`
- `student-docx.pdf`：`5afbffc07acca0b00596750df4c5ee51d59438249d61d0a872380ccb93cb6b9d`
- WPS源DOCX转换前/后：`45c9e97a8ef0a46aa970e11796637da3821782856d5e0bcb2cf275d5bfc4388f`（相等）。

**教师版**：WPS 2页，原生PDF 2页，WPS完成 UTC 2026-12-04T10:25:43.7814152Z，公式8个，图片15个。

- `teacher-docx.docx`：`8c49c9acd379ded968221eb41c01368ab6c4467b7438f5d48da05e24cbf0560e`
- `teacher-pdf.pdf`：`d9b7dbfd78cc13a5dae1424cea468eeec5de596a89fd2eb5fff7f0be3f8d412f`
- `teacher-html.html`：`73986eaf8f3756a830a2a58dcb6b781ed0f3da269488c284a2cc8f37bdbd0e57`
- `teacher-docx.pdf`：`2058aedc200b49c79400e79f406313f9b8d76988337992e44fc6471be615e41b`
- WPS源DOCX转换前/后：`8c49c9acd379ded968221eb41c01368ab6c4467b7438f5d48da05e24cbf0560e`（相等）。

## 4. 完整改动清单与保护检查

仓库内仅改以下7个已有文件，无新增源码文件：

| 文件 | 变更 | 与任务前改动关系 |
| --- | --- | --- |
| `crates/core/src/print_rules/figure_size.rs` | 每图独立物理长边基准及对应单测 | 原已修改，增量叠加 |
| `crates/desktop/src/export_service.rs` | 修正页尾夹具、增加混合图公共回归、接入高清 SVG 打印回退 | 原已修改，增量叠加 |
| `crates/render/examples/structured_input.rs` | 3处 caption=None | 任务前干净 |
| `crates/render/src/lib.rs` | 导出打印专用 SVG 栅格化函数 | 原已修改，增量叠加 |
| `crates/render/src/svg.rs` | 保留普通预览接口，新增打印专用回退并共享实际栅格化 | 任务前干净 |
| `crates/render/tests/high_fidelity.rs` | 高清回退边界/安全/源不变性测试 | 任务前干净 |
| `打印图片规则.md` | 物理基准、相对比例边界、高清回退规则 | 原已修改，增量叠加 |

依据 AGENTS.md 同步制作 Skill 的公共规则说明，额外仅修改 `D:/agent/skills/create-math-data-package/references/workflow.md` 一句：独立采样像素不能代表图间物理比例；必要比例使用确认过的 width_mm；保留批准素材。未改 Skill 的 Stage 2 内容、入口或其他副本。

Skill文件 SHA-256：变更前 `2e8d18d9fedd43b0da71ba15d3de4043aee5770e2b45e4b8d619386f092ecd00`；变更后 `60f3a12ea8ed857fd29fe68806ef9c30cedb053fb242672cf8af989a91d8a601`。

任务开始保存647个源文件（含既有未追踪实现）的逐文件哈希和副本。最终只有上述7个仓库文件变化，其余640个保持原样；没有删除既有文件。对比统一参数 `git -c core.quotepath=false status --short --untracked-files=all`，仅增加上述3个“任务前干净”文件的 M 状态，既有状态无减少，无新的非预期未追踪文件。没有 checkout/restore/reset，没有改 Cargo.toml/Cargo.lock/package.json，没有访问正式 data/。

受保护文件以下 SHA-256 均与本任务第一条命令建立的基线相同（使用本次基线，不沿用旧报告的历史哈希）：

- `dev-runtime/test-data/workspace/bank.sqlite3`：`6a150c4201871a116dcf52a34aa61d7403c3f1dce7cb36af6901f3fc78617910`
- `qa/answer-preprocessing-and-full-curriculum-research.md`：`9a9aaf5ca1df1fa1d297a33980545d92f5c73de3fc427a639f871dc4634abc0c`
- `qa/full-6book-curriculum-and-packaging-architecture.md`：`c1ead2207486d14e82232cb9e87dd0f4f3634c7ebdabb5d25746f902bf7c2900`
- `qa/stage1-curriculum-geometry-implementation.md`：`d05a1766a64fce5da35454b7b759f60c71b284776531a02db185fdfb638f85b6`
- `qa/stage2-pilot-and-implementation.md`：`c3c527188312e58c7f9ed58e684ecd2a96d2eaf4c24d53d7e297f95248010bed`
- `qa/taxonomy-geometry-optimization-proposal.md`：`0946d35547c50fb83d4115be362acf206f55f8fc705980796c74e5ec1317d4f5`
- `qa/stage2-pilot-sidecar.json`：`2a216f274867399721bcadf3291b850e71d2da692a56267a79f9659fd4a89edd`

所有本轮显式临时脚本、隔离库、PDF、页面图及隔离 Cargo/npm 缓存均位于 D:/Lab/1/qa/tmp_print_fix。已有 D:/Lab/1/.build 缓存仅按要求复用。报告路径 `qa/print-issues-fix-report.md` 已确认被 gitignore 覆盖；完工清理记录见下方。

## 5. 验证边界

本轮完成的是打印修复与限定样张实排，没有宣称完成新一轮推荐质量评判。没有重新制作课程 ZIP、修改题目内容、重跑全库导出或扩展答案审核产品行为。全量 Rust 测试覆盖已有业务回归；本轮未改前端，因此没有重复前端构建。Microsoft Word 与实体打印机未验，本机 WPS 和原生 PDF 已验。

高清 SVG 回退增加派生 PNG 的像素量，复用现有资产缓存；不改变布局毫米值，受4096边长与16Mi像素边界保护。没有引入第三方依赖。已确认的人工比例与批准源图保持，自动选项不再依赖跨素材采样密度。

## 完工清理状态（已完成）

修复、627项通过/0失败的最终默认工作区测试、隐藏WPS及原生PDF逐页验收、640个其他源文件与7个保护文件哈希复核全部完成。git diff --check 对7个修改文件返回0。已核验待清理目标为 D:/Lab/1/qa/tmp_print_fix，根及内部无重解析链接，相关 cargo/rustc/应用进程已退出。执行清理时，工具自动审批分别拒绝带路径校验的递归清理命令与显式 Remove-Item -LiteralPath D:/Lab/1/qa/tmp_print_fix -Recurse -Force 命令，均在创建进程之前返回 blocked by policy，无具体原因。没有改用其他引擎绕过限制。协调者随后独立核验目标目录无重解析链接并完成已授权清理；本 Worker 收到结果后亲自复核 Test-Path D:/Lab/1/qa/tmp_print_fix 返回 False，并再次核对开发库、5份旧报告及旧 sidecar 共7个保护文件的 SHA-256，全部与任务基线一致。清理阻塞已解除，本任务无遗留临时目录，仅新增保留本报告；源码测试与实排结果无需因清理而重跑。
