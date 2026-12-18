# Retrieval V2 离线增强流水线（新包总控 & 历史分波）

命令从 `D:\Lab\1\pipelines\retrieval_v2` 运行。默认 Python 已安装 Pillow。

## 一、通用新课程包与存量补边入口（推荐：`run_package_v2.py`）

针对任意全新/修订课程 v3 ZIP（以及存量已分类课程只补双向推荐边），统一使用 [run_package_v2.py](run_package_v2.py)。该入口默认在 F 盘独立目录安全克隆当前全库（`B0` 冻结快照 + 带标记可写克隆 `W`），绝不修改原始库，也不依赖历史 2,160 题波次目录或 `qa/v2_full_2160`：

```powershell
# 1. 全新或修订课程 ZIP：克隆、课程合并三方摘要对账、盲解封存、动态节点导出
python -B run_package_v2.py plan --mode package --zip <绝对课程.zip> --batch-dir <F盘独立目录> [--base-data-dir <基线库>]

# 2. 存量课程仅补双向推荐边（如 g8-term1-week15 25 题，绝不改写题目/profile/草稿）
python -B run_package_v2.py plan --mode edges-only --course-id g8-term1-week15 --batch-dir <F盘独立目录>

# 3. 执行与续跑（默认离线 replay；联网推理须显式传 --provider web --web-scope new,old,ref，默认 --workers 3 并发且跨阶段复用单 MCP 会话）
python -B run_package_v2.py run --batch-dir <目录> --provider replay --replay-dir <回放目录> [--workers 3] [--local-compare-only] [--require-reference-resolution] [--until <阶段>]
python -B run_package_v2.py approve-figures --batch-dir <目录> --review <逐图审批patch.json>
python -B run_package_v2.py resume --batch-dir <目录> [--workers 3] [--ack-blocked <event_id>] [--manual-compare <manual_compare.json>]
python -B run_package_v2.py status --batch-dir <目录>
python -B run_package_v2.py verify --batch-dir <目录>
```

### 核心契约与退出码
- **模块架构（单向无环 DAG）**：`run_package_v2.py`（总控状态机，默认 `--workers 3`、`1..6`，跨 `solve`/`verify`/`classify`/`edges_a`/`edges_b` 懒启动并复用同一 `WebGeminiTransport` 会话，全缓存命中时不启动浏览器）、`package_store.py`（隔离克隆、EXE 新鲜度/能力探针、UTF-16 命令行分块、只读 gzip/profile 读取、双次幂等导入）、`package_content.py`（盲解封存、白名单确定性对照与疑难二次核对、动态 333 节点/63 模型/14 锚点严校验分类，复用 2×2 拼图与小尾批最优合并）、`package_edges.py`（全库一次 `candidates --top-k 12` 拆分 `N→All`/`O→N`、全量网页端精判下的无损枢纽端点聚类、保守对称镜像、概念防火墙与双文件边交付）、`web_runner.py`（延迟加载的网页传输适配器，共用 `.build/.gemini_web.lock` 与 20s 上传错峰）。
- **零导入副作用**：`import common` 不再自动创建 `qa/v2_full_2160/work/tmp` 或改写全局 `TEMP`；仅在显式调用 `init_runtime()` 或历史 `--wave` 入口时初始化。
- **双边包交付（二选一导入）**：发布目录同时输出 `package_edges_v1.json`（全库双向增量 `N→N + N→O + O→N`，导入已含外部老题端点的同源库）、`package_edges_internal_v1.json`（仅包内子集，导入空白/独立库）及 `package_edges_dependencies.json`（外部端点依赖说明，非 Rust sidecar，禁止传给 `edges-import`）。
- **单图哈希审批（20 退 2 保 18）**：每幅答案图按独立编译键 `C` 与审阅键 `V` 缓存与签收；修改并重编被退回的少量 `.tex` 不会失效其他已批图的审批。
- **退出码**：`0` 完成/no-op；`1` 源库保护或数据完整性错误；`2` 参数/模型结构/质量校验失败；`3` EXE 过旧/缺依赖/模型不可用；`10` `blocked=true` 硬熔断（必须人工恢复并 `--ack-blocked <event_id>` 才允许续跑）；`20` `WAIT_TEX`/`WAIT_VISUAL` 等待 `.tex` 或逐图目检；`21` 需人工裁决（课程冲突、教师已采纳/拒绝保护态、严格参考未决、未授权覆盖已有边 `K`）。

---

## 二、历史全题库 2,160 题分波运行（冻结保留）

工作区根目录可通过 `RETRIEVAL_V2_ROOT` 指定（默认 `qa/v2_full_2160`），选择和导出使用 `work/ro_ws`，基线及后续分类、边只导入 `work/ws_current`。

[混合流水线](README_V3_HYBRID.md)列出 03b、05a、06 与 07 的实际调用和分工。源题 PNG 复绘另见[独立闭环](../png2svg/README.md)。两者共用开发根目录 `.build/.gemini_web.lock` 账号锁。

[common.py](common.py) 历史入口优先从开发根目录的 `dev-runtime/feichang-math.exe`（回退 `.build/cargo-gnu/debug/feichang-math.exe`）调用原生命令，SVG 预览渲染器为 `.build/cargo-gnu/debug/examples/svg_previews.exe`。历史脚本（`00`–`08`、`apply_closure_patch.py`）依赖原 492 题基线与固定波次，已冻结保留仅用于历史回放，新包请一律使用上方 `run_package_v2.py`。首次初始化历史波次先运行 01，再用 `python -B 00_preflight_source_audit.py --wave all` 检查生成的 selected.json 和导出题面，然后才进入 02。

## Wave 1 启动与续跑

```powershell
$wave = 'w1_ch15_ch17'
python -B -X utf8 02_run_neon_wave.py --wave $wave
```

`--max-batches 1` 运行首个待处理批次。`--batches b001_text b002_text` 指定批次。`--force` 重新运行选中的已完成批次。其余波使用 `work/waves_index.json` 中的波名。单账号只启动一个运行器。退出码 10 表示网页端阻止继续请求，保留现场并检查账户或服务状态。遇到遗留的 `.build/.gemini_web.lock`，核实其中 PID 对应的程序已退出，再移走该锁。查看 `neon_run_summary.json` 中的体例告警、违规 SVG 和未完成批次。每批保留原始响应。

## 本地插图、分类与候选

1. 完成本波全部批次后运行 `python 02b_prepare_tikz_groups.py --wave $wave`。本机制图人员按各组 `tasks.json`、原图和答案执行 LaTeX/TikZ 制图，检查标签、位置与构造，输出 `gN/rendered/q题号.svg` 及标准 `compile-report.json`。
2. 运行 `python 02c_embed_wave_tikz.py --wave $wave`，核对 `tikz/contact_sheet.png` 后进入分类。无图且没有 answers_ready.json 时可直接运行下一步。重新生成批次答案后需同步更新图稿及回填。
3. 运行 `python 03_validate_and_shard_classify.py --wave $wave`。分类人员根据 `CLASSIFY_GUIDE_V2.md` 逐份读取 `classify/shards`，将含 `entries` 的结果以对应文件名写入 `classify/outputs`。在周末作业中，逐题核对领域提示。
4. 运行 `python 04_merge_classify_and_candidates.py --wave $wave`。将 `edges/shards` 的每个候选对按 `EDGE_GUIDE_V2.md` 精判，写入同名 `edges/outputs` 文件。分类、边的累积写入按 Wave 1 至 7 顺序运行。
5. 运行 `python 05_merge_edges_and_audit_pack.py --wave $wave`。查看 `concept_firewall.json`、`audit/sample_answers_tikz.json` 及 `audit/sample_classify_edges.json`。成功后以 `audit/commit.json` 确认两个累积文件均已发布。验证、双次导入及回环通过前，保留上次发布文件。原生解析器有单文件大小限制，超限时按完整条目分块，先检查全局身份唯一性。

`01_pack_all_waves.py` 在首次初始化时创建源库快照、复制资产、导入基线；随后复用快照和累积库。批次只上传规则、题面及 PNG，原生导出的历史答案留在本地。