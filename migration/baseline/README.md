# 旧实现基线捕获

开发期对照工具，运行项目已有 Python 环境；不进入 Rust 发行包。
必须指定一个不存在的输出目录，工具在导入任何 backend 模块前设置 `MATH_BANK_DATA_DIR=<output>/workspace`，只处理虚构数据。

```powershell
.venv\Scripts\python.exe migration\baseline\capture.py --output qa\rust-migration\baseline\run-20261023 --repeats 3
```

每个输出目录包含：

- `environment.json`：旧进程 source_revision、Python/SQLite/依赖版本、机器环境和关键源码 SHA256。
- `python-json-hashes.json`：实际 `course_package.canonical`、`content_exchange.digest`、`package_import.hashes` 产生的固定向量。每项含输入 JSON、UTF-8 原文、hex、base64、SHA256；字段基线还登记字段是否存在。
- `protocol-fixtures.json`：真实 v2 ZIP 预览、确认导入及重复预览产生的包摘要、来源摘要、题目/课程基线，以及真实模板响应字节及填写预览基线。
- `synthetic-course.zip`：与 fixture 对应的确定性虚构 v2 包；只含自制三角 SVG，没有正式素材或原稿。
- `query-performance.json`：1000/10000 题的首页、翻页、标签筛选、AND 大小写折叠搜索、题号快捷查询和目录聚合的原始计时与中位数。
- `api-inventory.json`：当前实际注册的 API 路由、签名、源码位置及制作 CLI 入口；记录已关闭直接 HTML 导入入口。
- `基线报告.md`、`artifacts.json`：范围、差异、未验证边界及输出文件校验。

性能测量先做一次独立 JSON 解码探针（同时预热），再做 3–5 次无探针计时。不是冷启动或端到端 UI 测量，不宣称可靠 P95。
`workspace/` 是可丢弃的合成题库和独立备份；正式 `data/`、外部原课件和批准素材不作为输入。

Rust 读取 fixture 时，以 `input_json` 的数字类型和字面值为输入，并直接比对 `expected_hex` 和 `sha256`。
`content_digest` 使用带默认空格的 Python JSON；`course_canonical` 使用紧凑 JSON。不能以 Rust 默认序列化替换任何一种。
`field_vectors[].question_json` 经过每个字段的 `get` 选择后再序列化；完整题目/课程对象基线不做字段选择。
`content_template.actual_response` 是 API 响应体，其紧凑序列化与内容预览基线不是同一算法；模板自身没有额外哈希字段。
未配对代理字符作为拒绝向量登记。超 u64 整数的向量用于暴露不兼容，不能静默舍入；其是否可出现在某项协议中须独立判断。

## 代表导出

```powershell
.venv\Scripts\python.exe migration\baseline\export_samples.py --output qa\rust-migration\baseline\exports-20261023
& migration\baseline\render_word.ps1 -DocumentPath qa\rust-migration\baseline\exports-20261023\semantic-sample.docx -OutputDirectory qa\rust-migration\baseline\exports-20261023\native-render
pdftoppm -r 110 -png qa\rust-migration\baseline\exports-20261023\native-render\word-native.pdf qa\rust-migration\baseline\exports-20261023\native-render\page
```

首个命令使用公共 `export_questions`，覆盖分式、根式、上下标、矩阵、选择/填空、计算小问、人工0/2行、单图、长题跨页及已审核/未审核答案。需要旧开发环境中的 Playwright、已安装 Edge/Chrome 与 Poppler，不下载浏览器。
第二个命令仅作为开发验收工具，通过原生桌面文字软件生成PDF，并将首个公式中的一个字符修改为 z 后另存副本，证明不是仅查XML标签；原DOCX只读打开且前后校验SHA256。最终发行实现不得依赖这个COM工具。
`Word.Application` 可能被WPS接管，必须根据 `application_path` 与实际 build 判断测试软件，不能仅看COM名称。
本机记录见 `exports-20261023/实际渲染验收.md`：只验WPS，未验真正Word；旧Edge的矩阵外括号与旧WPS页码位置存在可见差异。
