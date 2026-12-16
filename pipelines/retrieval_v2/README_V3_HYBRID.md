# V3 混合流水线 SOP（脚本接管机械活 + 网页端 Gemini 主力推理）

> **新课程包 / 存量单包补边入口**：全新或修订课程 v3 ZIP 与存量单包补边（`--mode edges-only`）请直接使用通用总控 [run_package_v2.py](run_package_v2.py)（详见 [README.md](README.md)），其 `web_runner.py` 沿用本规范的 `.build/.gemini_web.lock` 单通道锁、9 秒节流、`wait_seconds=90` 与 `blocked=true` 退出码 `10` 硬熔断红线。以下正文为历史 2,160 题 7 波冻结留档。

本规范记录 2,160 题分波升级方式。确定性处理交给脚本，网页任务负责批量推理，本机负责制图和实图复核。环境及初次运行顺序见[分波入口](README.md)。S0 依赖 01 生成的选题和导出材料。源题 PNG 复绘另见[独立闭环](../png2svg/README.md)。

## 一、职责划分总表

| 阶段 | 确定性脚本（0 模型 Token） | 网页端 Gemini (`gemini-web-mcp` 单通道) | 本机代理（仅保留不可替代项） |
| :--- | :--- | :--- | :--- |
| **S0 源题预检** | `00_preflight_source_audit.py` 自动扫出 `待判断`/无选项选择题/无空位填空/MathML 小数点 OCR 错位/重复子问号 | — | 仅人工/按需复核极少模糊边界 |
| **S1 打包** | `01_pack_all_waves.py` 只读导出、PNG 转换、≤10 附件打包 | — | — |
| **S2 答案** | `02_run_neon_wave.py` 串行调度、断点续跑与作图占位。纯文本、带图、作图分别按 10、6、4 题分批，带图与作图另按 7、6 张图切批 | `gemini-neon-task` 批量出标准答案，分类另走 S4 | — |
| **S3 TikZ 绘图** | `02b_prepare_tikz_groups.py` 拆组、`02c_embed_wave_tikz.py` 压平回填与拼图渲染 | — | `xelatex.EXE` / `compile_math.py` 编译 + **100% 300 dpi PNG 实图目检与坐标微调** |
| **S4 极简分类** | `03_validate_and_shard_classify.py` 原生门禁 + `03b_run_neon_classify.py` 打包/回填 source_key、4 项绑定字段和原样 answer_html，再由 04 合并生成候选 | `gemini-neon-task` 纯文本默认 25 题，图批按 8 题或 7 图切分 | 0 消耗（仅原生校验报错批次介入） |
| **S5 有向边精判** | `05a_run_neon_edges.py`：**① 既有审定逆边自动镜像复用**；**② 波内无向对去重（砍 30–40% 量）**；**③ 自动回填双端哈希与镜像 `diff_zh`**；**④ `lint_edges.py` 硬查概念防火墙/跨学段/16-17逆向/字数 15–80/原生 `edges-validate`** | `gemini-neon-task` 文本默认每批 50 对，图批按 24 对或 7 图切分（纯文字仅 2 附件：`EDGE_GUIDE_V2.md` + `pairs.md`） | 0 消耗（仅对 lint 告警特例人工复核） |
| **S6 独立盲审与闭环** | `06_run_neon_audit.py` 结构预检并打包 05 生成的抽样材料；`apply_closure_patch.py` 读声明式 `patch.json` 同步修订相关文件 + 重建 `ws_current` + 双次幂等 + 回环 + 正式库完整性校验 | **`gemini-carbon-task`（独立跨型号）** 批量独立盲算答案与脱敏分桶边盲审（边样本至多 64 条，答案每批最多 20 题、边最多 32 对，均限 8 图） | 仅在含 TikZ 配图波次负责 100% TikZ PNG 实图目检 |
| **S7 终局全库补判** | 全库 2,160 个 profile 完整性检查、以 `usable` 题为候选查询源执行 `candidates --top-k 12` 差集扫描 + 逆边镜像复用 + 无向去重 | `gemini-neon-task` 集中精判真正缺失的新增有向对 | 隔离库双次导入、导出回环，发布合并文件与 global_commit.json |

## 二、网页端单通道队列调度红线
1. 始终共用唯一进程锁 `.build/.gemini_web.lock`，严禁双进程并发抢 Cookie。
2. 任何脚本遇到 `blocked=true`（退出码 `10`）必须立即硬停上报，严禁自动重试、换号或绕过。
3. 网页端批处理脚本提供逐批 checkpoint。07 仅复用与输入和批次指纹匹配、校验通过的结果。每次网页请求最多 10 个附件。

4. 02、03b、05a、06、07 通过 stdio 启动同一 MCP 虚拟环境的 serve，固定代理 http://127.0.0.1:7890、worker 1、最小间隔 9 秒。先列模型（refresh=false），02 和 03b 检查账号，其他三者还核实目标模型。提交与轮询均使用 wait_seconds=90。预检不可用返回 3，02、03b、05a、07 汇总批次失败可返回 2，06 结构预检不通过默认退出 1。异常与参数错误另计。不要套用 PNG 的共享冷却和 blocked.json 机制。

## 三、阶段命令与落盘范围

以下命令从项目开发根目录运行，脚本位于 `pipelines/retrieval_v2/`。波次参数使用脚本的目录名，例如 `w6_ch18` 或 `w7_ch19`。

| 脚本 | 参数及行为 |
| --- | --- |
| `03b_run_neon_classify.py` | `--wave` 必填。可用 `--model`、`--text-limit`（默认 25）、`--batches`、`--force` 和 `--pack-only`。 |
| `05a_run_neon_edges.py` | `--wave` 必填。可用 `--model`、`--pair-limit`（默认 50）、`--batches`、`--force` 和 `--pack-only`。 |
| `05_merge_edges_and_audit_pack.py` | `--wave` 必填，可用 `--seed`（默认 20261207）。生成审计样本和预审提交记录。边样本按档位和波内/跨波分桶，每桶最多 8 条，总上限 64 条。 |
| `06_run_neon_audit.py` | `--wave` 必填。可用 `--model`（默认 `gemini-carbon-task`）、`--force` 和 `--pack-only`。另有 `--allow-mech-fail` 允许带预检缺陷继续，不代表通过。 |
| `apply_closure_patch.py` | `--wave` 和 `--patch <JSON 路径>` 必填。执行隔离工作区回环验证并保存闭环凭证。 |
| `07_global_backfill_edges.py` | 可用 `--model`（默认 `gemini-neon-task`）、`--pair-limit`（默认文本 50 对，正整数，图批最多 45 对及 8 个 PNG 附件）、`--external-mirrored`（外部镜像 JSON，纳入指纹与校验）、`--batches`、`--force`。可择一使用 `--pack-only`、`--no-publish` 或 `--publish`。 |

`--pack-only` 在支持它的脚本中跳过网页端，但会写入计划与附件。07 还会通过本机 `feichang-math.exe retrieval candidates --top-k 12 --ids ...` 生成候选块。07 要求 7 波闭环、2,160 个唯一 profile 与只读题库键集合完全对齐，候选查询只以 `usable` 题为源。

07 的计划和批次结果保存在 `global_backfill/plans/<plan_fingerprint>/`。输入快照、模型、批大小或 top-k 变化时切换计划。指定 `--batches` 仅执行所选批次，所有批次通过校验后才自动发布。要只执行批次，用 `--no-publish`。显式 `--publish` 要求本计划的全部结果齐全，并在缺失时退出报错。自动镜像只复用绑定一致、理由方向中性且差异文案可安全交换的逆边，其他关系可核验外部镜像，余下交由网页端重新精判。
