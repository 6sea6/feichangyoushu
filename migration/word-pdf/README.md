# Word 转 PDF 开发验收工具

已在 Windows + **WPS Office** 环境下验证，输入项目导出的 `.docx`，由已安装的 **WPS Office** 实际分页并导出 PDF。自动适配 64 位 / 32 位 WPS COM 自动化，在隐藏的独立进程中运行，不操作桌面、不点击窗口，无需手工“另存为 PDF”，也无需另装转换软件。

## 调用

在项目根目录运行：

```powershell
& .\migration\convert-word-to-pdf.ps1 -DocumentPath '<绝对路径>\试卷.docx' -OutputDirectory '<仓库根目录>\qa\word-render'
```

也可将一份 DOCX 拖到根目录 `Word转PDF.cmd`，或运行：

```cmd
Word转PDF.cmd "<绝对路径>\试卷.docx" "<仓库根目录>\qa\word-render"
```

不指定输出目录时，保存到项目 `.build\word-pdf\文件名-内容哈希\`。输出同名 `.pdf` 和 `.render.json`；后者记录真实引擎路径、版本、页数、公式/图片数量、源文件前后SHA256、只读状态及进程退出情况。

源文件已在WPS中打开时，可读取磁盘上已保存的版本，无需关闭用户窗口；哈希读取允许文件共享，转换仍只读。未保存的窗口内编辑不属于磁盘DOCX；转换过程中源文件发生改变则停止，不将结果当作已验收版本。

检查环境，不转换文档：

```powershell
& .\migration\convert-word-to-pdf.ps1 -Check
```

默认超时120秒，可用 `-TimeoutSeconds 60` 修改。已有输出默认拒绝覆盖；明确需要重转时使用 `-Overwrite`。中文、空格和括号路径均已验证。仅支持 DOCX。

## 什么时候需要转换

- 修改 Word 的表格、段落绑定、制表位、公式、图注或分页规则时，需要实际渲染 DOCX 检查。Word 和原生 PDF 共用图文规则，分别按各自的分页预算输出。检查程序 PDF 和读取 ZIP/XML 均无法单独证明 WPS 中的实际分页。
- 纯数据、界面文字等未影响Word排版的修改，不默认重复转换。只选必要的整卷或边界用例，已证明像素不变的页面复用已有检查。
- 生成PDF后仍要实际渲染页面检查，转换成功不等于视觉验收通过。

## 实现与边界

- 工具优先明确调用 `KWPS.Application`，不使用名称含混的 `Word.Application`。本机后者已被WPS接管，而且WPS的 `Application.Name` 也会返回“Microsoft Word”；结果以实际可执行文件路径标识为WPS，不冒充真正Microsoft Word验收。
- 工具自动探测本机 `KWPS.Application` 所在的 64 位或 32 位 COM 注册视图，并启动对应位数的 Windows PowerShell 宿主执行隐藏转换；路径从本机注册信息读取，不写死安装盘符，不修改文件关联、注册表或Office安装。
- 每次启动新的隐藏WPS实例，只读打开源文件，禁用宏，不加入最近文件，不保存原文；完成后核对源字节并退出自己的实例。发现可见/非空既有会话或无法确认新进程归属时停止，不更改已有会话。
- 超时只终止本次工作进程及已确认归属、仍隐藏的自动化进程，不按 `wps.exe` 名称批量结束进程。失败保留独立诊断目录，不把旧PDF当作新成果。
- 本工具用于 Word 实排验收。桌面程序的 Word 和 PDF 导出由内置布局及各格式的输出器完成，可在没有 WPS 的环境中运行。用其他 Office 阅读器打开或编辑 Word 后，分页以该阅读器的实排为准。

历史实测确认两份试卷共 9 页经隐藏进程转换的 PDF 与手工 WPS 导出逐像素一致；最新跨入口 WPS 实排验收记录归档于 [docs/README.md](../../docs/README.md)。
