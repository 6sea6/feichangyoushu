# Rust 课程制作命令

多课时 `course preview` 与目录下载共用分组：HTML 为一个文件，Word/PDF 每课时各一份。多文件报告保存在 `exports.docx.files` / `exports.pdf.files`；仅单课时时仍返回原单文件报告。各份题目从1编号，题篮保留整份组卷行为。

同一个 `feichang-math.exe` 提供桌面及 `course` CLI。所有输入、数据及输出路径使用绝对路径；不传 `--data-dir` 就不会导入用户题库。PDF 预览需要当前 Windows 桌面用户会话。

`--formats html docx pdf` 中的 `pdf` 由 WebView2 按原生 PDF 预算输出，保留原像素及可用矢量。Word 和 PDF 使用共同的图文布局规则，分别核算分页。

`course preview` 默认不显示答题占位▲；加 `--answer-placeholder` 后，Word/PDF使用与目录、题篮相同的居中占位规则，HTML仍不添加。此开关不改写题目或已有数据包。

```powershell
$courseApp = Join-Path (Get-Location) 'dev-runtime\feichang-math.exe'
& $courseApp course build --manifest '<绝对路径>\manifest.json' --assets '<绝对路径>\assets.json' --output '<绝对路径>\课程.zip' --revision 1 --require-figure-complexity --require-panel-grid
& $courseApp course validate '<绝对路径>\课程.zip'
& $courseApp course import '<绝对路径>\课程.zip' --data-dir '<独立题库绝对路径>'
& $courseApp course preview '<绝对路径>\课程.zip' --output '<独立预览绝对路径>' --formats html docx pdf
```

打印预览默认在 `preview-result.json` 记录阶段耗时、候选数量、拒绝原因和最终调整。需要逐题页码或逐次试排记录时，在同一条 `course preview` 命令中加入 `--print-diagnostics`。DOCX 与 PDF 的打印中间稿和题目布局分别保存在 `print-diagnostics/docx` 与 `print-diagnostics/pdf`。拆成多个课时时再按文件序号分目录。

上述 EXE 由根目录 `启动斐常有数.cmd` 增量更新，日常开发不制作安装包。`--overwrite` 明确允许覆盖已有构建或预览成果。冲突导入默认保留本地内容；`--use-incoming` 只能提供当前预览确有冲突的稳定来源键。各命令支持 `--report <绝对JSON路径>`；预览还保存 `preview-result.json`，错误会以非零退出码报告。PowerShell 调用 GUI 子系统 EXE 时可用 `Start-Process -Wait -PassThru` 等待并检查退出码。

旧命令 `python -m backend.course_package ...` 现在只转发新 EXE；可用 `MATH_BANK_DESKTOP_EXE` 指定绝对 EXE 路径。它不再调用 Python 导出器，也不用于证明最终程序依赖 Python。旧排版实现已删除。模块级 export_package_preview 同样转发 Rust；原始题目列表的 Python export_questions 已停用。历史静态回归样本继续由 Rust 测试读取。

构建复用批准记录的当前候选，核对批准版本和选用字节；PNG/WEBP/SVG 保留原字节（SVG 须通过 `crates/core/src/svg_safety.rs` 安全校验），静态 JPEG/GIF 转为 PNG 并核对尺寸、RGBA、ICC，动画拒绝。三格式预览与目录、题篮调用同一导出服务。数学题句号统一使用英文 `.`，只修改导出文本副本。

CLI 构建或校验通过不能替代真实 WPS 实排、原生 PDF 逐页检查或离线 HTML 交互验收；完整架构验收记录见 [docs/README.md](../docs/README.md)。

正文空位正规化生成的 `data-blank-width-mm`、`data-blank-width-em` 与编辑入口采用同一校验白名单，构建、校验和导入保留已确认的填空线宽度；不需删除空位或缩短填空线来通过校验。

## 制作端布局复核

默认沿用数据包 Skill 的 AI 逐页排版验收：按上述 build/preview 命令生成成果，AI 实际查看全部目录、题目和续页，修正并保存分页与必要位置，再进行独立导入再导出验收。普通 HTML 导出不强制运行机器布局检查，也不要求机器报告。

需要辅助定位时，可选 `course preview <候选ZIP绝对路径> --output <检查目录绝对路径> --formats html --check-layout`，原生检查输出 layout-report.json，失败附 PNG 且退出非零，保留供 AI 查看和修正的 HTML。可选 `course build ... --require-layout-review <报告绝对路径>` 会拒绝失败、过期或覆盖不完整的报告，并保留已有目标。这两个参数不是默认制作或发布的强制步骤，不能代替全部页面的 AI 视觉验收。完整规则见根目录数据包协议和制作Skill。

## v3 稳定身份与整库升级

构建只发布 v3；所有题保存显式 source_key，pages 是当前正文与确认布局的唯一来源。旧版 ZIP 导入直接拒绝。`course import <ZIP> --data-dir <独立目录> --preview-only` 只生成对比报告，不应用导入。`course export-library --data-dir <目录> --output <ZIP>` 导出全库。用户明确授权并完成独立验收后，`course migrate <完整v3.zip> --data-dir <目录>` 备份并建立新基线，拒绝不能对应的题，保持个人数据与数字 ID；会采用迁移包的确认内容。详细字段见根目录数据包协议。

## 连续正文与局部图带

制作、导入和正文编辑共用明确视觉转录行的正规化规则；普通段落、人工课堂位置、材料及小问边界不猜合。Word/PDF由公共导出模型先利用现成空白，再按最少借位、上下平衡且奇数偏下的顺序规划局部图带，图带外恢复通栏；不新增数据包字段或用户设置。详细尺寸、边界及验收见[打印图片规则](../打印图片规则.md)。维护当前题库使用先扫描、独立副本验证、一致性备份和版本校验的服务，不因正文维护重建ZIP或递增课程版本。

单题课堂拆页使用 `revise_question` 维护工具的 `classroom-pagination` 操作。补丁指定题目 ID、稳定来源键、预期版本，以及原页 ID、新页 ID、段落边界的 UTF-8 字节偏移和续页图形实例 ID。服务从现有语义页生成两页并复用原素材，保留原稿和审核信息。先在独立副本验证目录及题篮导出的实际图文布局，并核对打印正文与题图数量。

人工确认的题型纠错可使用 `math-bank-core` 的 `revise_question_types` example：依次传入工作区、复核JSON、新备份、新报告的绝对路径。JSON是数组，每项包含 `id`、`source_key`、`expected_revision`、`question_type` 和非空 `reason`。工具通过现有编辑服务追加人工题型复核备注，保留历史分类证据，不直接改SQL或按题干关键词批量猜测；整批校验身份和版本后原子保存，保护正文、素材、课堂位置及审核状态，重复执行跳过已生效分类。先在独立副本确认有效题型、正常导出和内容守恒，再应用到已授权记录。

## 同 EXE 配套的 `retrieval` 与 `workspace` CLI

同一 `feichang-math.exe` 同时提供 Retrieval V2 / 推荐边与工作区维护子命令（离线只读命令遵循 **P1-A** 门禁：零写入，且拒绝存在未清理 WAL/SHM/journal 伴生文件）：

```powershell
$exe = Join-Path (Get-Location) 'dev-runtime\feichang-math.exe'

# Retrieval V2 与推荐边（完整规范见 create-math-data-package Skill）
& $exe retrieval inspect-snapshot --data-dir <绝对隔离工作区>
& $exe retrieval validate --sidecar <绝对retrieval_v2.json> --data-dir <绝对隔离工作区>
& $exe retrieval import --sidecar <绝对retrieval_v2.json> --data-dir <绝对隔离工作区>
& $exe retrieval edges-validate --sidecar <绝对edges.json> --data-dir <绝对隔离工作区>
& $exe retrieval edges-import --sidecar <绝对edges.json> --data-dir <绝对隔离工作区>

# 离线空间巡检与维护 dry-run（写入操作须显式 --apply 且仅在已备份隔离副本或明确授权后执行）
& $exe workspace space-report --data-dir <绝对隔离工作区>
& $exe workspace gc-assets --dry-run --data-dir <绝对隔离工作区>
& $exe workspace prune-recovery --dry-run --keep 3 --data-dir <绝对隔离工作区>
& $exe workspace compact-db --dry-run --data-dir <绝对隔离工作区>
```
