# PNG 题图复绘与审校

输入原 PNG、完整题干 Markdown 和 TikZ 技能 Markdown。脚本以同一账号单进程多槽运行 Gemini 网页任务，逐轮复绘、编译、验图和独立审校。每次 Judge 从新会话开始，只在修正 JSON 格式时续传该审核会话。绘图与审校契约均内置 `v11_font_margin_calibrated` 规则：
- 自动识别并拉平扫描倾斜、对齐多子图顶底与图名基线、规范 45° 均匀斜线与统一尺寸线出头；
- 双向约束字号贴近原图 1:1（控制在原图字高的 90%–100%，严禁超过原图 100%；与 1 px 自动裁边对齐后起稿字号为：紧凑图 `4–6 cm` 用 `11–13 pt`、标准图 `6–8 cm` 用 `12–14 pt`、宽多联图 `10–14 cm` 用 `13–16 pt`）；`compare_png()` 仅在内存展示副本上同步裁剪原图纯白扫描外框（不修改磁盘原图），Judge 明确免罚 1 px 自动裁边外框；
- 强制经 `unicode-math` + `latinmodern-math.otf` 将数字、数学字母及 Times New Roman 已覆盖的常用运算符/分隔符（`+ − = () [] / <> ± × ÷ ° ≤ ≥ ≠ ≈`）全部绑定真实 **Times New Roman**，仅全等 `≌`、斜平行 `∥`（Times New Roman 缺字且与项目 `fonts.rs` 保持一致）与中文使用宋体 `SimSun`（灰底需厚实笔画可用 `STZhongsong`），且本机 `tikz_compiler.py` 通过 `mutool info -F` 自动拦截匹配 CM、LMRoman、LMMath 等指定前缀的回退字体。

## 课程包双路线

[produce_figures.py](D:/agent/skills/create-math-data-package/scripts/produce_figures.py) 的 `init-plan` 和 `run` 复用 `run_png2svg_loop.run_item`、编译器、账号锁和单会话客户端。课程包可选 `--engine local-ai` 和 `--review-mode human`。下文单独运行 SVG 的参数与目录限制保持不变。课程包默认网页版 Neon，SVG 只自动放行 PASS，非数学彩图用 `COLOR_CLARIFY_PROMPT` 原图清晰化，失败只重复同一指令；纯黑白实墨书法艺术字/线稿在 `mode="color"` 下自动走本机零幻觉水平集高清化快路径（`local_monochrome_clarify` → 16 色 4-bit PNG，零网页调用，可在计划项中设 `"localClarify": false` 显式关闭）。可用 `--color-judge` 独立审查，保留原有标点和细开口；后轮低分辨率图不得覆盖前轮。详见[双路线命令与审批](D:/agent/skills/create-math-data-package/references/workflow.md#图片)。

- 黑白数学图与彩色几何、网格、坐标、面积、拼图、户型、勾股树等默认走网页版 Neon `svg`。TikZ 全路径 SVG 用 xcolor 忠实保留彩线、箭头、点与均匀平填，黑白图不加色。
- 非数学实景照片、3D 吉祥物、卡通漫画、水彩手绘插画、复杂渐变、金属或异形品牌图标默认走网页版 Neon `color` 零干预清晰化 → `prepare_candidate.py` 净白裁边 → `optimize_asset.py` WebP q=92；纯黑白高对比艺术字/单色线稿自动走本机水平集高清化 → `prepare_candidate.py` → 16 色 4-bit PNG（不触发网页生成）。
- 课程包 `produce_figures.py run --concurrency 3` 最多三槽。production_summary.json 的 concurrency_metrics 统计任务时间之和除以墙钟时间，包含等待及本地工作，不能单独证明网页生成重叠。查看 calls 的 first_active_at 和 last_active_at（Unix 秒）核对停止生成按钮的可见时间范围。

## 环境与路径

从 [开发根目录](D:/Lab/1) 启动，需要 MCP 虚拟环境、Pillow、完整的 TinyTeX 与 xeCJK、MuPDF、Edge、Node 和项目 SVGO。运行前先核实账号和模型并取得外发许可，下面两条运行命令会联网。见[账号与排障](D:/agent/skills/gemini-web/references/operations-and-troubleshooting.md)。

[tikz_compiler.py](tikz_compiler.py) 在导入时读取下表变量。显式设置最高优先级，请使用可信绝对路径。可执行文件其次用 shutil.which 搜索 PATH，最后回退旧位置。旧 T95 位于 scratch 下的 t95_png2svg_pilot/tmp，T96 为 t96_auto_loop_pilot。

| 环境变量 | 类型与发现规则 |
|---|---|
| PNG2SVG_TEX_BIN | 工具目录。自动查找 xelatex.exe 且要求同目录有 dvisvgm.exe，回退原用户目录的 CodexTikZ/TinyTeX/bin/windows |
| PNG2SVG_EDGE | msedge.exe，回退 Program Files (x86) 中的 Edge |
| PNG2SVG_MUTOOL | mutool.exe，回退 T95 的 mupdf-1.28.5-windows。缺失须另装 MuPDF 或指定可执行文件 |
| PNG2SVG_TEXMFHOME | 宏包树目录，未设则优先兼容 T95 的 texmf，目录不存在时沿用 TeX 环境及发行版默认值 |
| PNG2SVG_OPTIMIZER | optimize-svg.mjs，回退[项目优化器](D:/Lab/1/migration/svg-optimize/optimize-svg.mjs)，由 node 执行 |
| PNG2SVG_PILOT | 仅离线夹具父目录，默认 T96，须在 scratch 内，生产目录由 --work-dir 指定 |

## 参数和示例

在 PowerShell 先设置变量。将本次输入放入自选的 input 目录。--work-dir 必填且限指定 scratch 下，--html-out 必填，须为工作目录、scratch 或 qa/ 下的 .html。运行时临时文件、TeX 缓存和 Edge 配置置于工作目录的 runtime 内。

~~~powershell
$python = 'D:/agent/mcp/gemini-web-mcp/.venv/Scripts/python.exe'
$pipe = 'pipelines/png2svg'
$scratch = 'F:/LAB/AGENT/antigravity/scratch'
$env:TEMP = $env:TMP = $scratch
$env:PYTHONDONTWRITEBYTECODE = '1'
$job = "$scratch/png2svg_job"
~~~

**清单批量模式**。--manifest 接受非空 JSON 数组，每项包含唯一正整数 qid、png_path、question_md_path、skill_md_path。路径为绝对路径或相对清单目录。可选 desc 用于对比页。

~~~powershell
& $python -B "$pipe/run_png2svg_loop.py" --manifest "$job/input/manifest.json" --work-dir "$job/batch" --html-out "$job/batch/viewer.html" --concurrency 3 --max-rounds 3 --model gemini-neon-task --judge-model gemini-neon-task
~~~

**单图模式**。以下四个输入参数须同时提供，不能与 --manifest 混用。相对路径从当前目录解析。

~~~powershell
& $python -B "$pipe/run_png2svg_loop.py" --qid 1 --png "$job/input/source.png" --question "$job/input/question.md" --skill "$pipe/latex_tikz_skill.md" --work-dir "$job/single" --html-out "$job/single/viewer.html"
~~~

--max-rounds 可取 1–3，默认 3。--model 和 --judge-model 默认均为 gemini-neon-task，执行前按动态列表核实。可选 --whitelist-json 仅为 HTML 统计提供数据，不会过滤清单；可选 `--asset-catalog` 指向跨包只读 SQLite 目录（如 `F:/LAB/AGENT/antigravity/asset_catalog/catalog.sqlite`），支持精确 `source_sha256` 复用及 64 位感知 `dHash` 参考 TeX 种子（绝不盲批感知相似项）。

## 批次与断点

- 全库扩展时读取 png_936_whitelist.json，仅选 decision 为 whitelist_math_svg 的条目。按文件名去重，用现有只读导出材料取得完整题干。若同题有多个独立白名单图片，为每张图分配唯一正整数运行 ID，在 desc 中保留原题号及图片索引。按小批次写独立清单和工作目录，使用同一账号锁串行跑。
- 中断后原命令续跑。已完成的题和已落盘的阶段自动复用，模型、输入路径或内容、轮数或提示契约版本变更会拒绝使用旧断点。当前 MCP 的在途任务 ID 只存在服务进程内，重启后若明确返回 unknown task_id，脚本会保留原请求 ID 并重新提交该阶段一次。提交后、返回 ID 前若进程退出，服务端是否受理没有可查询的证据。
- --force 归档并重跑已完成题，在途题仍使用原断点。遇到共享 `.build/.gemini_web.lock` 只核实 PID 和进程归属后再处理遗留锁。
- 批次并发支持 `--concurrency 1..6`（默认 `1`；启用 Drive 通道后稳态可取 `3..5`）：单 MCP 进程内部启动多个 Playwright 任务协程，同一题图的 Drawer/编译/Judge 严格顺序且按 `conversation_id` 加锁防串话；本地 XeLaTeX/dvisvgm/SVGO（`--json-lines` 持久守护）/Edge 编译按轮目录隔离 `.edge-profile-*` 与显式子进程 `env` 并行执行（无全局 `os.environ` 修改、无全局 `compile_lock`）；仅本地直传通道保留多槽 `20s` 上传错峰及 `ProcessFile 1095` 后 `45s` 限速，0 附件与 Drive 链接调用免除上传错峰；单轮 Judge 解析异常时自动以全新独立会话对同一 `compare.png` 重试 Judge 一次，不将 `judge_error` 反馈给 Drawer 误触发重绘；触发账号阻断（退出码 10）立即清空待启队列并写 `blocked.json`。
- 退出码 10 和 blocked.json 表示硬停（含认证/配额阻断，以及 Gemini `ProcessFile` 限流 `BardErrorInfo 1095` 在 120s/240s 冷却退避后仍持续触发的情形）。为将 `ProcessFile` 调用量降低 ~73%，纯文本题干/TikZ 规范/上轮源码直接内联至提示词，每次 Drawer/Judge 仅上传 0–1 张图片（首轮 `source.png`，复审/修订 `compare.png`，同会话编译报错修订 0 附件）。原目录保留断点，原命令再次执行仍返回 10。检查账户与 MCP 状态由操作人员处理。程序不会切换账户、模型或代理。退出码 4 表示库 SHA-256 或 assets 文件数变化，同时硬停时优先返回 10。0 表示流程完成，未必全图 PASS。参数和未捕获异常另行报错。

- [gemini_client.py](gemini_client.py) 继承父环境中的 `GEMINI_MCP_DRIVE_REMOTE` / `GEMINI_MCP_DRIVE_MODE` / `GEMINI_MCP_DRIVE_PUBLIC_LINKS`（未设时自动回退读取 `~/.gemini/config/mcp_config.json` 中 `gemini-web` 的 env），未显式覆盖时代理默认 `http://127.0.0.1:7890`，Drive 通道启用时默认 `GEMINI_MCP_MIN_INTERVAL=7.0`（否则单槽 12 秒、多槽 20 秒），支持线缆级 `upload_mode` 参数（不写入断点比对键，兼容旧断点），多槽轮询间隔 1 秒并记录 `linked_drive_files` / `upload_routing`。故障重试与会话回退见[客户端契约](D:/agent/skills/gemini-web/references/solidified-workflows.md#批处理契约)。

## 结果判读

- 编译或本机校验失败回传精确错误，跳过 Judge。符合契约的 PASS 立即停止。其余候选按本机校验、裁决等级、分数、轮次排序。final/ 中可能有 FAIL 或未经有效评判的候选，投用以 run_summary.json 和逐轮证据为准。若各轮均无可用 SVG，最终候选为空。
- 每轮保留 figure.tex、编译器 stdout/stderr、可用 SVG、Edge 渲染和左右对照图，以及阶段请求及响应 JSON。`tikz_compiler.py` 在 Edge 渲染校验后自动按实墨包围盒将 `viewBox` 外围白边收紧至 **1 px（`0.75 pt`）**，再将 SVG 根宽高按 `viewBox` 统一为 `pt`（消除 `dvisvgm --pdf` 沿用 MediaBox 及 TikZ 不可见控制点带来的多余白边）。SVGO 改变视口、任一通道差值超过 24 的像素比例大于 0.2%、任一通道平均差大于 0.25，或优化后体积未变小，均保留经校验的标准化 raw.svg。
- 对比 HTML 将源 PNG、各轮 SVG 和并排对照图嵌在本地页面中，SVG 随布局宽度真矢量重绘。底部的原始产物链接仍需访问同一台机器上的对应文件。保留文件树后可用 build_compare_html.py 指定两个位置参数 run_summary.json 和目标 HTML，另可加 --whitelist-json 重新生成。
- 请求日志记录服务器运行时间、生成时间和本地往返时间。MCP 只在模型列表响应中稳定提供配额快照，同一配额窗口有读数前后差才可报告积分差值。单次 Task 缺少账单读数时，credit_delta 为空。
- TeX 使用 no-shell-escape、TeX 文件访问限制和对明显外部 I/O 命令的预检。它依赖预安装可信宏包，这些措施属于本地工具链限制。SVG 验证限制元素、属性、引用并要求实际非空渲染。

## 离线测试

~~~powershell
& $python -B "$pipe/test_png2svg_loop_offline.py"
~~~

测试通过后删除本次 offline_test 夹具。失败时保留该目录供排查。
