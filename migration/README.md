# Rust / Tauri 2 迁移

当前功能状态与定向检查入口统一维护在 [当前开发状态](current-status.md)。2026-10-29 的恢复隔离、草稿保存、缓存及测试入口修复见 [六项改进验收](../qa/workspace-state-20261029/README.md)。下文“原型”部分保留迁移历史，不作为现行功能缺失清单。

课堂图形修正与制作端 AI 逐页排版验收的最新改动、实际验收及范围见 [2026-10-27 记录](progress-20261027.md)。日常开发入口为根目录 `启动斐常有数.cmd`；下文早期发行原型记录不表示日常开发需要制作安装包。

2026-10-29 课程数据导入与题库数据包导出的算法优化、合成数据性能对照及回归范围见 [数据传输性能验收](../qa/transfer-performance-20261029/README.md)。本轮未修改公共排版规则。

目标为 Windows 10 22H2 / Windows 11 x64 的完整离线安装包，首次空库，程序与题库分发分离。保留 React 外观、题库协议、数学语义和公共排版；旧 Python 实现仅作开发对照，尚未被替换。

课程导入、编辑、填写、备份恢复、公共导出、制作 CLI 和生命周期均已有开发实现；完整发行验收另行进行。当前入口与验证范围见 [当前开发状态](current-status.md)，早期进度保留在 [2026-10-25 记录](progress-20261025.md)。源码具备功能不等于完成全部原生软件、触控和离线安装验收。

## 源码保护

修改前快照为 `backups/source-rust-migration-20261023-233244/source.zip`，177 个源码/配置文件，1,325,352 字节，SHA256 `f44ad2e6499d4752aa691e98f10fa956d752ce57fc26c4a9a7ddce06ceb5a74e`；旁边 `manifest.json` 记录逐文件 SHA256。初版快照混入的14个dev历史输出/构建缓存已从原ZIP剔除，保留源码直接取自修改前ZIP并逐项复核，没有用当前代码替代；过程见 `snapshot-verification.json`。正式 data、历史构建/输出、虚拟环境及前端依赖均排除。旧 backend 和制作入口保留。

## 早期原型模块记录（历史）

| 模块 | 当前可核对范围 | 尚未完成 |
|---|---|---|
| `crates/core` | 显式工作区、旧七表、WAL、投影分页/搜索、元数据并发事务、题篮/冻结快照/错题/复习、推荐/删除、Python JSON兼容、课程结构与纯合并、ZIP/原稿/v1备份校验 | 课程ZIP完整校验及事务应用、全文编辑、目录、填写结果、完整ZIP备份恢复、任务 |
| `crates/render` | 显式语义树、受支持MathML到OMML、DOCX原型、直接SVG渲染、打印HTML、PDF页码/精确ICC处理、固定PDFium串行校验、备用字体嵌入原型 | 完整LaTeX和旧布局、课堂HTML、字体完整覆盖与实际替代差异 |
| `crates/desktop` | Tauri窗口、明确只读IPC、隐藏WebView2打印原型、运行时就绪/超时、隔离测试渠道与本机NSIS原型 | 原生选择框、业务资源协议、全部业务接线、关闭保护、任务调度、干净断网安装升级验收 |

前端 `service.ts` 集中通信；当前桌面业务走明确原生命令，不回退调用 Python 服务。会话令牌、草稿协调和当前接线范围见 [当前开发状态](current-status.md)。早期接线证据保留在 [学习记录业务迁移](learning-business.md)。

## 早期原型验证路径（历史）

开发机使用 Rust 1.94.0、MSVC C++ Build Tools、Windows SDK、Node/npm；这些不是最终用户运行依赖。前端和Rust锁文件已经保存。从 **x64 Native Tools** 终端执行：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File migration\build.ps1 -Mode Test
powershell -NoProfile -ExecutionPolicy Bypass -File migration\build.ps1 -Mode Prototype -OutputDirectory E:\临时验收\Rust原型1
```

GNU工具链只作为本机补充测试：在MinGW-w64 gcc加入PATH后加 `-Toolchain gnu`。其结果不能冒充MSVC发行、干净Windows安装或原生软件验收。

`--prototype-pdf <绝对输出目录>` 创建独立隐藏WebView2，等待字体、图片解码及双动画帧，验证有效视口，再调用官方 PrintToPdf。A4与零API边距结合CSS单一页边距，默认页眉页脚关闭；完成后在临时PDF上加居中9pt页码。输出 `layout-ready.json` 与 `prototype-result.json` 供检查。有限两页样本已真实渲染；页码基线已按旧PDF实测校准。只有SHA256锁定的536字节标准Skia sRGB会转换图片字典，其他ICC保留；新颜色处理的真实输出验收另记。

`--prototype-fonts <绝对新JSON文件>` 查询系统字体；`--prototype-bundled-fonts <绝对新JSON文件>` 使用固定资源的DirectWrite私有集合并核对真实glyph run。均不创建题库、不扫描字体目录、不安装字体。三种官方备用字体及许可已锁定，见 `font-assets.json`。基础样本与扩展字形覆盖分开报告：STIX Two Math不含U+1D62，不能宣称完整覆盖；粗体/斜体独立字面尚未打包验收。

`--prototype-exports` / `--prototype-fallback-exports <绝对新目录>` 由同一EXE生成带相同构建指纹的打印HTML和DOCX；后者强制使用并嵌入备用字体。`--prototype-fallback-pdf <绝对输出目录>` 验证这些字体在WebView2中真实加载和输出。实际两页PDF字体描述符匹配三种备用字体；WPS虽保留22个可编辑公式，但数学字体替代为Cambria Math、中文出现Noto ExtraLight，不能据此宣布字体忠实度通过。真正Microsoft Word未测试。

PDFium 151.0.7881.0 / pdfium-render 0.9.4仅从EXE旁固定资源目录加载；先校验锁定SHA256并持有防写/删除句柄，所有原生对象与调用在一个专用线程内。无默认搜索、无系统库回退、无V8/XFA。损坏/零页/需密码PDF及并发调用的隔离测试通过；生成PDF经其校验后才原子发布。版本/来源/许可见 `pdfium-assets.json`；这不是完整发行依赖清单。

`--prototype-ui <绝对新目录>` 仅在新建独立空工作区中运行React与四个只读IPC，检查不存在记录的错误、禁止不可信导航、渲染窗口无业务命令权限，并记录实际IPC结果。Tauri内部`http://ipc.localhost`是WebView拦截的IPC传输，不是监听端口的HTTP服务；不能仅凭URL外形判定存在服务器。该测试不等于全部界面功能、可视验收或启动性能基准。

Rust测试固定向量放在 `crates/core/tests/fixtures`，不依赖历史QA输出目录。Tauri 2.12.6（tauri-build 2.7.5、@tauri-apps/api 2.12.5、webview2-com 0.39.1、windows 0.62.2）的内部runtime/macros/codegen/utils版本必须与当前Cargo.lock一起使用；独立更新其传递依赖曾造成API不兼容，须成组升级，不使用未记录的浮动构建。升级到2.12的直接原因：2.10的codegen只取ICO首项（16×16）作窗口图标，任务栏放大后模糊；2.12起按系统图标尺寸从EXE图标资源加载。打包链（固定的cargo-tauri 2.10.1、取自webview2-com-sys 0.38.2的WebView2Loader.dll、依赖清单）尚未随之升级，下次制作安装包前须先升级并重新验收；开发运行已核对EXE只导入该Loader已导出的两个函数。

GNU桌面单元测试额外链接Tauri已生成的Common-Controls v6资源，避免lib-test宿主缺少清单而在测试前报`0xC0000139`。仅测试条件生效，不复制系统DLL、不改变生产EXE的资源链接。MSVC测试宿主仍需在具备Build Tools的环境独立验证。

安全输入基础还包括严格JSON解析：按输入字节上限及128层容器预算拒绝重复键/无效输入，保留真实的`$serde_json::private::Number`等未知对象键，避免arbitrary_precision默认Value反序列化把它们误转为数字。题目记录读取共用该入口，元数据更新不能丢掉这些未知字段。超大十进制指数在语法层保留；业务尺寸/协议哈希仍须分别执行有限数值与旧Python规则校验，不能仅凭JSON语法通过就允许导入。

ZIP安全读取已封闭锁定库的EOCD回退路径，并按实际解压字节计数，见 `archive-validation.md`。v1备份校验仅在独立暂存目录只读检查schema、记录、哈希和引用，明确返回 `restore_ready=false`；完整内容、图片/PDF原生有效性和可恢复切换仍未完成，见 `backup-validation.md`。

所有课程CLI、完整发行包、正式导入和恢复仍未开放。`build.ps1 -Mode Release` 根据 `release-gates.json` 拒绝发布。官方x64 WebView2完整离线安装器已作为构建输入下载并锁定SHA256和签名，见 `webview2-installer.md`；现已内嵌于隔离测试NSIS。测试安装器在用户授权的 `E:\实验\4` 安装，复用本机Runtime 150.0.4078.65，**未执行微软Runtime安装器、未更新本机Runtime**。安装器自身PE版本不代表内部Runtime版本；最低版本及干净断网安装验收仍未确定。测试渠道与复验命令见 [隔离安装说明](test-installation.md)，不能用其替代完整业务发行验收。

## 证据与后续

- [旧基线捕获说明](baseline/README.md)：实际旧哈希函数与真实v2预览/应用向量、37路由、1000/10000题12组查询。
- [旧导出真实验收](../qa/rust-migration/baseline/exports-20261023/实际渲染验收.md)：PDF渲染、WPS实际公式编辑；真正Microsoft Word尚未测试。
- [数据核心审计](../crates/core/README.md)：版本、动画、JSON、ZIP流限制与恢复流程差异。
- [功能矩阵](兼容矩阵.md)：逐类登记接线和验收状态。
- [本批实际记录](progress-20261024.md)：63项Rust测试、同指纹Release打印/IPC、图片流不变、离线安装器输入与未通过边界。
- [课程核心迁移核对](course-core-plan.md)：有效v2字段、分组冲突与pending同版选择等规则；只读计划不代表已实现。
- [依赖许可证清点](dependency-inventory.md)：锁文件/目标/构建依赖分类与许可正文缺口；不是最终再分发通过清单。
- [Windows隔离安装原型](test-installation.md)：用户指定E盘目录、独立身份和数据根、固定Loader及原许可、安装/卸载/重装的实际证据与未验证边界。
- [学习记录业务接线](learning-business.md)：已安装20命令闭环、题篮/冻结快照/错题复习、元数据编辑/推荐/删除、课程纯合并对照及仍未启用的完整导入。

不承诺未测量的体积、内存或倍数。实际完成记录必须区分结构测试、真实渲染、原生软件、断网安装及触控实机，不能相互替代。
