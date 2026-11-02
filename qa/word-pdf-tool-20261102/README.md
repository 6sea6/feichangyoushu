# 项目内 Word 转 PDF 工具验收（2026-11-02）

## 结论

Word实际渲染仍有必要：DOCX的表格、段落绑定、制表位、公式和分页由阅读器计算，原生PDF使用独立渲染路径，结构断言也不能证明实际页数和位置。仅在修改涉及Word排版时选择必要用例转换，不将它扩大为每次开发都全卷重转。

本机可以自动完成：WPS Office 12.1.0.29161的COM注册在32位视图，明确调用 `KWPS.Application` 可启动隐藏独立实例。`Word.Application` 被WPS接管，WPS自身的Name也返回“Microsoft Word”，因此按实际可执行文件路径记录为WPS。未安装新Office、LibreOffice或字体，不修改文件关联或注册表。

入口：根目录 `Word转PDF.cmd` 与 `migration/convert-word-to-pdf.ps1`；说明见 `migration/word-pdf/README.md`。根目录AGENTS和现有制作Skill已加入优先使用后台工具的规范。不是新增Skill，不替换程序内原生PDF，也不改发行依赖。

## 最小充分验证

- 第8周整卷：4页、211个OMath、6幅内嵌图；自动PDF与用户手工WPS导出的4页逐像素一致。
- 期末模拟整卷：5页、189个OMath、9幅内嵌图；通过根目录CMD入口自动转换，与用户手工WPS导出的5页逐像素一致。复用此前对这9页完成的逐页视觉检查，并查看自动转换的代表性页面。
- 两份源DOCX只读打开，前后SHA256一致；图片、公式和分页不因自动化转换改变。真实引擎、版本、只读状态和进程归属均写入 `.render.json`。
- 在另一个独立隐藏会话保留一份已打开的只读文档时转换第二份试卷，原会话转换后仍有1份文档、只读、隐藏；转换器未关闭它。该会话完全由测试创建，未操作用户现有文档。
- 中文、空格、括号路径和Windows PowerShell 5.1的根目录CMD调用通过。重复输出、非DOCX、缺失输入均在启动渲染器前拒绝，既有PDF不变。
- 使用生产控制脚本副本和故意阻塞的独立WPS测试worker验证10秒超时。仅结束本次worker及明确归属的隐藏自动化实例，没有输出伪成功PDF；原先存在的2个WPS后台进程保留。超时诊断在timeout-case目录。

超时测试的控制脚本副本属于生成物，不提交。运行 `prepare-watchdog.ps1` 会将当前生产控制脚本与 `fixtures/stalled-worker.ps1` 复制到新的 `.build/word-pdf-watchdog-*` 目录，并返回该路径；在该目录调用转换脚本、设置 `-TimeoutSeconds 10` 可重复上述超时检查，避免使用过时的生产脚本快照。仅执行准备脚本不会启动WPS。
- 初始探测遇到的32位哈希命令可用性和COM参数按引用传递兼容问题已修正；正式工具使用.NET SHA256和明确的COM引用参数。探测异常退出留下的本任务私有空实例已按PID、启动时间、路径及命令行核对后清理，未按进程名批量结束WPS。
- 工具正常完成后退出私有实例，输入/输出失败保留具体诊断；不显示或点击桌面窗口，不关闭用户会话。

## 证据与范围

`verification.json`、`pixel-comparison.json`、`converted-week8/*.render.json`、`converted-grid/*.render.json`、`hold-after.json`、`guards.json`、`timeout-case/*/timeout.json`和`renderer-check.json`。

实际测试的是本机WPS；没有把它称为真正Microsoft Word验收。两份DOCX本来就含全部内嵌素材，未新增测试外链、受密码保护或损坏文档的兼容性。工具适用于当前开发验收，未写题库、批准素材或外部原文件，未制作数据包和安装器。
