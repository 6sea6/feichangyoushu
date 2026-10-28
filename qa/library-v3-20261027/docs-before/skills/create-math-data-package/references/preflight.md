# 环境预检

在批量转录、处理题图和请求用户审批前，定位项目并确认本次路线可用。只检查实际选中的路线；后来增加 LaTeX 等路线时补查新增部分。预检不安装软件、不改全局配置、不导入正式题库。使用端不需要制作依赖。

## 当前 Rust 项目路线

`D:/实验/1` 已改用 `feichang-math.exe course`：先确认目标 EXE 的 `course --help`，然后对本次最小合成输入运行 build、validate、独立 import 和三格式 preview。PDF 使用随应用的 WebView2，图像/SVG/公式由同一 Rust 实现处理；此路线不运行下文历史 Python 导出器的 Playwright、python-docx、ReportLab 依赖检查。源 PDF 阅读、候选图片制作或新 LaTeX 绘图仍按实际所用工具检查其制作端环境。真实成果依然必须查看，WPS/Word 的实际使用者与未验证边界如实记录。项目个人版接受 WPS，不要求另装 Word。最终用户运行不依赖本 Skill 的安装位置。

以下 Python 预检脚本说明只保留给旧版差异基准及仍使用这些制作工具的任务，不能据此让 Rust 导出回退旧引擎。

排版仍由 AI 逐页实际查看并确认全部目录、题目和续页；普通构建及导出不要求机器布局报告。用独立合成输入确认保存的分页与必要位置在全新临时库导入再导出后保持一致。仅在本次使用可选布局辅助工具时，补查 --check-layout 的页面结果、异常截图及 --require-layout-review 的报告绑定；不把这条辅助路线变成每次制作的强制预检。命令和字段以[项目接口](project-contract.md#命令入口)为准。

## 发现运行时

先读项目 AGENTS.md、requirements.txt 与实际导出入口。桌面任务通过 load_workspace_dependencies 获取当前捆绑 Python、Node 和工具目录；不猜缓存版本路径。优先复用项目可用环境，捆绑和系统环境作为候选，不预设任何一个具备全部依赖。

用任意可运行的 Python 启动本 skill 的标准库预检脚本：

```text
python <本skill>/scripts/preflight.py --project <项目目录> --python <捆绑Python绝对路径> --source-pdf --raster --formats html pdf docx --output <制作目录>/preflight.json
```

按本次材料删去不适用的选项。--python 可重复，显式候选优先，再检查项目 .venv、启动脚本的 Python 和 PATH 中的 python。脚本按实际 import 结果选择环境，记录失败原因；制作与 LaTeX 可各用一个已确认环境。--output 不覆盖现有报告，复查时换新文件名。

## 按路线检查

| 路线 | 参数及所查内容 |
| --- | --- |
| 数据包构建 | 始终检查项目 backend.course_package 可导入及其图像依赖；不载入 storage |
| 原 PDF 清点/原稿入包 | --source-pdf：PyMuPDF |
| 新栅格候选处理 | --raster：Pillow 与本 skill 的候选处理脚本；先确认可用图像工具，AI 是否调用仍按入口要求 |
| HTML 查看或 PDF 导出 | --formats html / pdf：Playwright 和项目选择的本机浏览器；本项目 PDF 要求 Edge，不能静默改成其他引擎 |
| Word 导出及渲染验收 | --formats docx：python-docx、PDF 渲染依赖和本机渲染器发现；--word-renderer 可指定 word（Word.Application COM 接口）或 libreoffice。COM 检查32/64位注册并记录实际产品，WPS 不能冒称 Microsoft Word；非 Windows 环境不能选 COM |
| SVG 在 Word 中使用 | --svg：加查现有导出器的 SVG 转换依赖；LaTeX 与 docx 同选时自动检查 |
| LaTeX 几何/函数图 | --latex geometry / function：共享供方、fontTools、真实字体、XeLaTeX、转换器、宏包与栅格化；函数路线另查 PGFPlots。可传 --tex-bin、--font-dir、--poppler-bin |
| 修改 Skill 后校验 | --validate-skill：仅此时为 quick_validate.py 选择含 PyYAML 的环境；PyYAML 不作为制作包依赖 |

报告中的 available 只表示依赖发现成功。渲染器已注册、命令存在或模块可导入，都不能证明真实调用成功。

## 制作前确认可用性

使用报告中的绝对 Python 路径和工具参数，按所选路线完成一次最小调用，记录命令、结果与失败原因；已有本轮相同环境的成功记录可复用。

- PDF 来源：用 extract_sources.py 实际读取一页并渲染，确认中文输出使用 UTF-8；扫描件另需视觉转录，不把 OCR 能力误报为已具备。
- HTML/PDF/Word：通过项目公共 export_questions 输出一个含中文和原生数学公式的最小内容。实际离线打开 HTML；PDF 实际生成并渲染。Word 先生成 DOCX，再用选定渲染器转成 PDF/图片。若 render_docx.py 依赖的 LibreOffice 不存在，而本机 Word/WPS COM 可用，采用隐藏的新实例渲染测试副本，记录实际产品，关闭本次实例，不关闭用户文档。
- LaTeX：经共享 compile_math.py 实际编译一个最小图，检查 SVG/PDF/PNG 输出与字体。复用共享样式和正常适配器，不另写编译引擎、不启用自动安装宏包。
- 栅格处理：确认 prepare_candidate.py 在所选 Python 可调用；正式图仍需逐图处理、自查与审批，预检不能代替。

某一路失败时先完成其他独立工作，修复或选择符合既有要求的可用环境后再开始依赖该路线的批量制作；不得到审批结束后才报告整条输出路线不可用。自动报告和最小调用记录仅存制作端，不进入发布 ZIP。
