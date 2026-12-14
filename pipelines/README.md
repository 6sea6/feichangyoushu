# 固化自动化流水线（`pipelines/`）

本目录集中维护本项目已实战验证的两条 Gemini 网页任务与题库自动化流水线。两条流水线共用唯一账号进程锁 `.build/.gemini_web.lock`（相对仓库根目录），运行时临时目录与产出均置于独立临时目录或隔离目录，绝不直接写入本地正式题库（若本机存在 `dev-runtime/test-data/workspace`）。

| 目录 | 用途 | 入口文档 |
| --- | --- | --- |
| [png2svg/](png2svg/) | 数学题图 PNG → LaTeX/TikZ → XeLaTeX + `dvisvgm --no-fonts` + `SVGO app_safe_p4` → 独立视觉 Judge 自动闭环（支持单图与 3 并发批处理） | [png2svg/README.md](png2svg/README.md) |
| [retrieval_v2/](retrieval_v2/) | 全题库 Retrieval V2 混合批处理流水线（S0 预检、S1 打包、S2 盲解、S3 制图、S4 分类、S5 有向边精判、S6 跨型号独立盲审与闭环、S7 全库补判） | [retrieval_v2/README.md](retrieval_v2/README.md)、[retrieval_v2/README_V3_HYBRID.md](retrieval_v2/README_V3_HYBRID.md) |

配套外部技能说明可按本机技能安装目录查看 `gemini-web`（`SKILL.md`）与 `create-math-data-package`（`SKILL.md`）。
