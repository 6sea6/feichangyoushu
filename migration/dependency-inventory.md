# 依赖清点（2026-10-24）

## 状态与边界

这是**依赖与许可证证据清点**，不是再分发许可审查通过，也不是最终安装包 BOM。完整逐项数据见 [dependency-inventory.json](dependency-inventory.json)。

只读输入包括现有锁文件、本机 Cargo registry 缓存及现有前端 `node_modules`。未下载依赖、修改锁文件、安装组件、触碰正式 `data` 或运行全量业务测试。仅新增本清单与 JSON；未改 Rust/前端源码。

本次目标明确为 `x86_64-pc-windows-gnu` / Rust `1.94.0-x86_64-pc-windows-gnu`。不能把 GNU 原型清点冒充未构建的 MSVC 发行清单。

## 可复核输入

| 输入 | SHA256 |
| --- | --- |
| `Cargo.lock` | `3517e0a32e73bcb0dcca0beb890a733e794518c49e27ff00fbd9c4fd8658894a` |
| `frontend/package-lock.json` | `5ae4743347d0673f3df397a66148dbd0871c3035e1c8cac86566dbfdce3b95d1` |
| 本次过滤平台的 Cargo metadata 原始 UTF-8/BOM 输出 | `cd45d38691169f23fa0a98af94f52f47795bfb37c6911570dfb97bacdccd8f4e` |

Cargo 采集命令：

```powershell
cargo +1.94.0-x86_64-pc-windows-gnu metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-gnu
```

元数据临时采集文件位于构建缓存，不进入应用：`C:\codex_tmp\math-bank-rust-gnu\dependency-metadata-gnu.json`。JSON 逐包保留名称、版本、registry 源、锁中的归档校验和、目标是否选中、启用 features、直接依赖声明及种类、license 声明、缓存许可证/NOTICE 的包内相对路径、字节数与 SHA256。registry 校验和是锁文件记录，未将每个解压缓存文件重新等同于已验证的归档。

## Rust 分类

| 分类 | 数量 | 含义 |
| --- | ---: | --- |
| Cargo.lock 全部包 | 589 | 含所有平台与 3 个项目包，不代表全部装入程序 |
| GNU 平台 metadata 选中 | 364 | 含 3 个项目包、运行候选及 host/build/proc-macro |
| 锁中存在但本目标未选中 | 225 | 不能列作 Windows 实际携带依赖 |
| 项目直接外部依赖 | 24 | 按选中版本计数；每个 workspace 与 normal/build 声明保留在 JSON |
| 桌面运行依赖候选 | 294 | 正常依赖可达性，包含 3 个项目包；非实际链接字节证明 |
| host/build/proc-macro 候选 | 225 | 构建脚本、过程宏及其正常/构建依赖 |
| 上述两类同时可达 | 155 | 分类有重叠，**不能相加当作发行数量** |

从桌面包出发，normal 边进入运行候选；proc-macro 或 build 边切换为 host/build；host/build 内继续沿正常和构建边追踪。dev 边不当成发行依赖。当前项目未声明单独 `[dev-dependencies]`；单元测试仍使用正常依赖。Cargo 的 feature 统一、跨目标 host 编译和 LTO/裁剪使该图不能精确替代最终二进制审计。

全锁中 388 个包可从项目/缓存读取元数据（含 3 个 workspace 包），其中 24 个本 GNU 目标未选中；其余 201 个未缓存包的 license 保留为 `null`，不联网补齐或猜测。所有 361 个 GNU 选中的外部包都有 license 声明，但这不证明完整许可正文、嵌套第三方 NOTICE 或所有义务已收集。

### 尚缺独立许可正文

扫描得到 23 个本目标选中外部包未发现独立许可证/NOTICE 文件：

`alloc-stdlib@0.2.4`、`convert_case@0.4.0`、`fxhash@0.2.1`、`mac@0.1.1`、`match_token@0.1.0`、`phf@0.10.1`、`phf@0.8.0`、`phf_codegen@0.8.0`、`phf_generator@0.10.0`、`phf_generator@0.8.0`、`phf_macros@0.10.0`、`phf_shared@0.10.0`、`phf_shared@0.8.0`、`selectors@0.24.0`、`unic-char-property@0.9.0`、`unic-char-range@0.9.0`、`unic-common@0.9.0`、`unic-ucd-ident@0.9.0`、`unic-ucd-version@0.9.0`、`webview2-com@0.38.2`、`webview2-com-macros@0.8.1`、`webview2-com-sys@0.38.2`、`winapi-x86_64-pc-windows-gnu@0.4.0`。

“未发现”仅指当前已缓存 crate 包及下述命名扫描；不表示没有版权、无许可或不能再分发。部分源文件/README 含许可头或上游许可链接，仍需保留原文并核实适用版本。特别是 `webview2-com` Rust 包许可与微软 WebView2Loader/Runtime 许可属于不同对象，不能互相替代。

本目标选中包中 `cssparser@0.29.6`、`cssparser-macros@0.6.1`、`dtoa-short@0.3.5`、`option-ext@0.2.0`、`selectors@0.24.0` 声明 `MPL-2.0`。这五项单独列入待审查范围；本清单不选择双重许可、不提供已满足源代码/通知义务的结论。

SQLite、SVG/图片解码器、字体/Unicode 数据及其他 crate 内嵌原生源码可能有单独许可。crate 顶层 SPDX 字段不能自动覆盖这些来源。Rust 工具链/标准库与 GNU/MinGW 的实际输出 DLL/链接产物也需单独完成发行审查。

## 前端分类

| 分类 | 数量 | 含义 |
| --- | ---: | --- |
| 前端锁文件包 | 121 | 不含根项目，包含跨平台可选 bundler 二进制 |
| 当前 node_modules 已安装包 | 71 | 所有已装 package.json 的版本均与对应锁条目一致 |
| 生产依赖图 | 5 | 浏览器 JavaScript 候选，不是 Node 进程依赖 |
| dev/build 图 | 116 | TypeScript、Vite、React 构建插件及传递工具等 |

生产候选逐项为：

| 包 | 锁定版本 | 声明 |
| --- | --- | --- |
| `@tauri-apps/api` | 2.10.1 | Apache-2.0 OR MIT |
| `lucide-react` | 0.468.0 | ISC |
| `react` | 19.3.0 | MIT |
| `react-dom` | 19.3.0 | MIT |
| `scheduler` | 0.28.0 | MIT |

五个生产包均找到独立许可正文。已安装构建包中缺独立许可正文的是 `@esbuild/win32-x64@0.25.12`、`@rollup/rollup-win32-x64-gnu@4.64.6`、`@rollup/rollup-win32-x64-msvc@4.64.6`。宿主 `esbuild`、`rollup` 包含各自正文，但是否及如何适用原生子包仍待核实，不能把父包文档自动当成子包审查通过。

JSON 记录每项 `dev`、`optional`、直接/传递类别、操作系统/CPU 条件、当前是否安装。未安装的跨平台包仅保留锁的元数据。生产分类仍不能证明每项都进入最终 JS，也不能排除构建工具生成代码需保留的通知；最终应检查实际生产 assets 与安装器文件清单。

## 许可证文件扫描与限制

扫描包目录中深度不超过 8 的 `LICENSE/LICENCE/COPYING/COPYRIGHT/NOTICE/UNLICENSE` 名称及其点、连字符或下划线后缀，另读取 Cargo 明确的 `license-file`。排除明显源码、source map、图片和字体扩展名，避免把 Lucide 的 `copyright.js` 图标误记作版权声明。共记录 Rust 缓存候选文件 666 项、已装前端候选文件 69 项；文件名与哈希便于追溯，**未逐份审查正文**。

该扫描不是完整法律/嵌套供应链审查，也不复制源码包、license 文件或构建依赖到运行目录。原始许可文件的最终收集、合并通知、修改记录、适用版本和缺失项解决仍是发行门槛。

## 外部二进制与字体

以下资源另有专门版本/哈希/许可证据清单，不能只看 Rust/npm lock：

- [pdfium-assets.json](pdfium-assets.json)：PDFium x64 DLL 与已保留的原生第三方通知；`pdfium-render` wrapper 单独列入 Rust 清单。
- [font-assets.json](font-assets.json)：Noto Serif SC、Liberation Serif、STIX Two Math 的原始字体、OFL 与 NOTICE。
- [webview2-installer.json](webview2-installer.json)：官方离线安装器输入、签名和原始条款；当前未集成 NSIS，未执行安装，不能据此宣称安装验收通过。
- [external-components.json](external-components.json)：WebView2Loader、已测共享 Runtime 等原型记录；Loader 再分发条款与应用通知仍待完成。

## 运行时与最终门槛

- 当前 GNU Rust/前端依赖记录未包含 Qt；这是依赖图观察，不是所有嵌套原生文件的穷尽证明。
- Node/npm 仅用于前端构建与本次清点。React/依赖的编译后 JavaScript 保留不等于携带 Node 运行时。
- Python 仍存在于旧基线及开发比对工具；Rust 原型的依赖图不要求 Python，但整体功能迁移与最终发行不调用旧后端仍须单独验收。
- WebView2 是单独许可的共享运行时；原型导出不要求浏览器 EXE 或 Office。打开/编辑 DOCX 仍需 Word/WPS。
- 最终需按通过门槛的构建目标、构建指纹及安装包实物重新生成清单，收集实际许可与通知，并核对 GNU runtime/标准库/WebView2Loader 等非 lock 对象。本次**不更改任何 release gate，不声明已具备最终再分发条件**。

本次最小验证：两份输出可解析；Rust 全锁身份、GNU 元数据身份、前端锁路径一一覆盖且无重复；已安装前端版本匹配；选中包的正文候选 SHA256 重新核对；两份输入锁哈希保持不变。未运行无关业务/导出/全库测试。
