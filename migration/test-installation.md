# Windows 隔离安装测试原型

用户授权的唯一安装目录为 `E:\实验\4`。这是独立测试渠道，不是可替代旧程序的完整发行版本。正式 `data`、旧版工作区和外部原课件不用于安装测试。

## 隔离与入口

- 安装产品名和快捷方式：`斐常有数测试版`；标识：`cn.feichang.mathbank.test`。
- 主程序：`E:\实验\4\feichang-math-test-install.exe`。
- 数据仅位于主程序旁 `test-data`，下分 `workspace`、`webview`、`logs`、`cache`、`recovery`。不使用正式渠道的 LocalAppData 数据根，也不自动扫描旧数据。
- `test-install` 编译特性在任何启动模式之前固定测试身份。正式特性构建遇到测试配置会在创建数据目录/数据库之前拒绝启动。
- NSIS 模板来自固定 Tauri CLI 2.10.1，仅加入测试目录检查。安装目标限于上述目录，检查父目录和目标不是重解析点；卸载还要求专属标记。该检查不等于针对恶意目录替换竞态的完整安全证明。
- 卸载删除已知程序资源、注册和快捷方式，不删除 `test-data`。测试安装器不加入自启动、后台服务或托盘。

## 构建与安装复验

当前本机使用 PowerShell 7、GNU Rust 1.94.0 和固定 MinGW；这不是 MSVC 发行验收。脚本内工具/目标目录显式固定在 `C:\codex_tmp`，源码、配置和资源都在本项目；前端执行锁文件 `npm ci --offline`，Rust 使用 `--locked --offline`。

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File E:\实验\文1\migration\build-test-installer.ps1 -OutputDirectory E:\实验\文1\qa\rust-migration\test-install-20261024\新的构建目录
pwsh -NoProfile -ExecutionPolicy Bypass -File E:\实验\文1\migration\test-install.ps1 -BuildResult E:\实验\文1\qa\rust-migration\test-install-20261024\新的构建目录\build-result.json -ReportDirectory E:\实验\文1\qa\rust-migration\test-install-20261024\新的安装报告目录 -KeepRunning
```

初次安装要求 `E:\实验\4` 是空的普通目录，且不存在测试渠道卸载注册。`-ResumeInstalled` 只用于从已经安装的同一校验包继续复验，仍检查文件摘要；它不跳过启动/卸载/重装验收。脚本通过原生安装器安装，不手工拼装安装目录。旧失败包的修复必须重打包并由安装器重装，不能仅补拷 DLL 后声称安装包通过。

WebView2 使用 `offlineInstaller` 并内嵌固定官方 x64 完整离线安装器。Tauri CLI 自身仍会对微软滚动地址执行 HEAD；固定 URL、缓存文件和生成 NSIS 引用均核对，不一致即停止。因此当前不宣称构建机完全断网重打包通过，详见 `installer-tools.md`。

## 打包兼容修复

1. Tauri NSIS 在打包期间只把主 EXE 的唯一 `__TAURI_BUNDLE_TYPE_VAR_UNK` 标记改为 `__TAURI_BUNDLE_TYPE_VAR_NSS`，然后还原源 EXE。`installer-payload.ps1` 严格按官方算法在内存计算预期安装摘要，记录三个字节偏移，不修改源文件。安装文件必须与完整预期摘要一致，不能因“打包会改字节”放宽校验。
2. 本机 CLI 自身为 MSVC，但应用为 GNU；未指定跨目标时 NSIS 没有自动加入 GNU 必需的 Loader，导致第一次实际启动 `0xC0000135`。测试配置现显式把固定 `resources/webview2-loader/WebView2Loader.dll` 映射到安装根目录；构建前后核对 SHA256，安装后再核对。固定副本来自锁定 `webview2-com-sys 0.38.2` 的 x64 文件，不依赖已有 Cargo target 产物，也不从系统目录复制。
3. Loader 的跨盘绝对资源路径被本版本资源处理器错误解释；改为项目相对固定资源。fonts 和 PDFium 保持原相对目录，并按实际安装文件逐项比对清单 SHA256。
4. v4 在没有 devUrl 时已经嵌入前端，但直接 Cargo 构建未启用 `custom-protocol`，仍编译为 Tauri dev 模式。v5 固定启用 `test-install,custom-protocol`，将该特性纳入构建指纹，安装启动探针必须返回 `packaged_protocol=true`。所有直接启动以安装目录作为工作目录，不借用源码目录。

## 验收口径

只有全部断言通过才生成 `installation-result.json` 的 `passed-local-prototype-install-tests`：

- 安装程序、根 Loader、字体/PDFium 等全部资源与预期摘要一致，桌面/开始菜单快捷方式和 HKCU 卸载入口存在。
- 普通主窗口启动路径运行空库、四个只读 IPC、错误语义、导航和渲染页权限探针，报告真实解析成功，不能只依据退出码或空报告。
- 重复启动后只保留一个测试进程；一次有限进程树/TCP 样本不含 Python、Node、外部浏览器、控制台子进程或所属监听端口。
- 实际卸载删除程序、注册和快捷方式，整个工作区文件清单与SHA256（包括实际非空SQLite WAL及SHM）和合成保留文件不变；同包重装在再次打开数据库之前复核相同清单，启动后仍为空库、构建指纹一致。不能仅校验4096字节主数据库就断言WAL模式数据保留通过。

测试脚本为卸载准备而强制终止自己启动的普通交互实例，必须与用户正常关闭窗口验收区分。启动探针自行退出；这里不宣称未保存提示、运行任务退出保护或正常关闭完整通过。

本机已有共享 Runtime 150.0.4078.65，并有开发工具。未测试缺失 Runtime、无 Python/Node/浏览器/Office 的干净 Windows、完全断网安装、升级不同版本、DPI 或实机触控。Computer Use 内核在初始化前失败，不能把窗口可见 API 断言写成人工视觉验收。

## v5安装基线（历史）

本节记录首轮安装原型。最新安装已更新为学习记录业务测试包，20命令和实际安装验证见 `learning-business.md`；v5历史摘要不可用于校验新EXE。

最终本机测试包为 `qa/rust-migration/test-install-20261024/installer-build-v5/feichang-math-prototype-x64-setup.exe`，233290202字节（222.483 MiB），SHA256 `f072b320c5710c903697201546ae994a15a61ebdfbf296a5c3bd93aa26f01307`。主程序安装后摘要为 `f17e095635a1e8140eb1b4288ca9c0cef4cac8ac7b2341c3cc093973af91c1e0`；构建指纹为 `4ad7e54e432d910b2f860d1447099c6f7f6fa91c80034bd102ed434c1ea020f6`。

最新完整安装复验报告为 `qa/rust-migration/test-install-20261024/installed-run-v5-wal/installation-result.json`，状态 `passed-local-prototype-install-tests`。32个资源逐文件SHA256通过，包含根Loader、PDFium、备用字体及SDK LICENSE/NOTICE。测试身份、普通可见窗口路径、`packaged_protocol=true`、空库16题分页默认值、四个只读IPC、导航/ACL、单实例、无所属TCP监听的有限进程样本、卸载保留完整SQLite工作区及同包重装均通过。九项当前桌面单元测试和Rust格式检查通过；未重复无业务变更的63项基础集成套件。

早期v2因缺Loader不能启动；v3因跨盘绝对资源路径失败；v4先通过本机基础安装测试；v5补齐正式资源协议和Loader原许可。失败日志及早期报告保留，不可当成最终包或最终验收。v4到v5仅为同版本原型经卸载/重装替换，不代表不同正式版本的升级测试。最初安装报告只核对主DB，发现WAL校验缺口后增加共享工作区快照检查；最新v5-wal实际覆盖4096字节DB、103032字节WAL及32768字节SHM。合成守卫测试还确认WAL改1字节和SHM缺失均会拒绝。

`installed-run-v5/size-sample.json` 为一次关闭应用后的逻辑文件长度采样：程序32416247字节（30.915 MiB，含卸载器与资源，不含数据/共享Runtime）；已有Runtime 150.0.4078.65版本目录889619182字节（848.407 MiB，不含其他版本/Updater）；测试数据27794582字节（26.507 MiB，其中WebView用户目录27654631字节）。这些是分开的实际口径，不是占用磁盘块大小或性能基准，缓存也不承诺保持该大小。没有测量新完整应用的冷热启动、总内存或导出性能。

实际安装EXE从安装目录执行隐藏WebView2两页备用字体PDF原型，PDFium校验、Poppler逐页渲染目视与独立编码图片流回读通过；指纹与安装主界面一致。记录见 `installed-pdf-v5/实际渲染验收.md`。这不是完整三格式导出或主窗口人工视觉验收。

## 未完成范围

目前有20个明确业务IPC，题篮、快照、错题/复习、推荐/删除及题目元数据编辑已接线；课程导入、全文/答案/公式编辑、目录、填写结果、完整备份恢复和完整三格式导出仍未接齐。现有 React 中未迁移的按钮会明确报错，不调用旧 Python 服务，也不恢复直接 HTML 路径导入。导出原型不等于完整课堂 HTML 或所有旧布局通过。

字体替代、公式字形覆盖、Microsoft Word 实测、完整公共排版和 MSVC 工具链仍有门槛。Loader 已从官方固定 SDK 原包独立核对同字节 DLL，并保留原 LICENSE/NOTICE；v5 配置携带这两份原文，安装校验包括其 SHA256。它们不能用 crate MIT 代替，也不表示完整依赖许可清单已经通过。原包及原始响应证据见 `qa/rust-migration/test-install-20261024/loader-sdk-evidence/`。测试包仅用于本机隔离验证，`release_enabled=false` 保持不变。
