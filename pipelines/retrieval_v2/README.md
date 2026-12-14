# 全题库 V2 分波运行

命令从仓库的 `pipelines/retrieval_v2` 目录运行。默认 Python 已安装 Pillow。运行网页任务脚本（02 / 03b / 05a / 06 / 07）前，若当前 Python 环境未安装 `mcp` 与 `gemini_web_mcp`，请通过环境变量 `GEMINI_WEB_MCP_ROOT` 或 `GEMINI_WEB_MCP_PYTHON` 指定本地 `gemini-web-mcp` 目录或解释器，运行器会按需切换；如需代理请自行设置 `GEMINI_MCP_PROXY`。工作区根目录可通过 `RETRIEVAL_V2_ROOT` 指定（默认 `qa/v2_full_2160`），选择和导出使用 `work/ro_ws`，基线及后续分类、边只导入 `work/ws_current`。

[混合流水线](README_V3_HYBRID.md)列出 03b、05a、06 与 07 的实际调用和分工。源题 PNG 复绘另见[独立闭环](../png2svg/README.md)。两者共用开发根目录 `.build/.gemini_web.lock` 账号锁。

[common.py](common.py) 优先从开发根目录的 `dev-runtime/feichang-math.exe`（回退 `.build/cargo-gnu/debug/feichang-math.exe`）调用原生命令，SVG 预览渲染器为 `.build/cargo-gnu/debug/examples/svg_previews.exe`。导入 common 就会创建 `work/tmp` 并重定向临时目录。历史脚本依赖原 492 题基线与固定波次，不能直接套用新库。首次初始化先运行 01，再用 `python -B 00_preflight_source_audit.py --wave all` 检查生成的 selected.json 和导出题面，然后才进入 02。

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