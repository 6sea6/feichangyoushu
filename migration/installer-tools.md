# Tauri 原生 NSIS 工具输入

日期：2026-10-24。仅准备固定构建输入，不安装系统工具、不运行安装器、不构建应用，也不写入 `E:\实验\4` 或正式 `data`。

## 固定输入

`installer-tools.json` 登记完整 URL、GitHub asset ID、字节数、API SHA256、实测 SHA256 和 Tauri 内置的 SHA1。下载保存在 `vendor/build-tools`，原始 release API JSON、关键固定源码与许可证一并保留。

| 输入 | 固定版本 | 字节数 | SHA256 |
|---|---|---:|---|
| cargo-tauri Windows x64 MSVC | 2.10.1 | 7443301 | `50a3ed1c43f75ea3b6e7233a52d8a7c994cfffd98d8545ff397db8b464338d9c` |
| Tauri 提供的 NSIS ZIP | 3.11 | 2361546 | `c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1` |
| nsis_tauri_utils.dll | 0.5.3 | 34304 | `5ba143b5db4a87d32d6e7802e033330aae56cbceabe0d1e3ba41948385ad4709` |

CLI tag 固定提交 `9b17a7aeae9a83222ffe829aa4e2d8a5ba6bed8c`。NSIS provider 的 `826d39332614fbeefc9dbdbcb8c7ffa38a20af34` 只是打包仓库 tag 提交，不冒充 NSIS 上游源码提交；插件提交为 `13d9edd27b69310e108d6fbd49f90992f8a05390`。这些 API 摘要不是签名供应链证明。

Windows PowerShell 5.1 已实际完成默认离线准备，CLI `--version` 输出 `tauri-cli 2.10.1`，`bundle --help` 正常。解压后关键 EXE/DLL 及预置 WebView2 的字节数、SHA256 记录在清单 `extracted_files`。CLI EXE 为 15053312 字节，SHA256 `81b408cd5e29a1770e6d35aa42dfa926e53c1c9d358c0d67e18875854dca1a87`。

## 准备与缓存

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\migration\vendor\build-tools\prepare-tools.ps1
& 'C:\codex_tmp\math-bank-installer-tools\cli-v2.10.1\cargo-tauri.exe' --version
```

脚本默认不联网，复核 ZIP、插件与已锁定的 WebView2 安装器，再解压/复制到唯一允许的临时根；存在的文件若不一致则拒绝，不覆盖未知工具。不会运行 NSIS、WebView2 或应用。CLI 自带 EXE 与文档/许可证完整保留。NSIS ZIP 的全部内容及许可也保留。

预置缓存：

```text
C:\codex_tmp\math-bank-installer-tools\.tauri\NSIS\makensis.exe
C:\codex_tmp\math-bank-installer-tools\.tauri\NSIS\Plugins\x86-unicode\additional\nsis_tauri_utils.dll
C:\codex_tmp\math-bank-installer-tools\.tauri\x64\f699d81e-69ce-4b09-aa07-23ff2713045b\MicrosoftEdgeWebView2RuntimeInstallerX64.exe
```

固定 CLI 的受支持配置是 `bundle.useLocalToolsDir=true`；其缓存根实际上是 `cargo metadata` 返回的 `target_directory/.tauri`，而不是 CLI 所在位置。打包方须把预置 `.tauri` 复制到其明确的 Cargo target 目录，或明确使用该目录作为 target。默认配置则使用 `%LOCALAPPDATA%\tauri`。审计的固定代码没有 `TAURI_BUNDLER_TOOLS` 覆写，不应假设这个环境变量可用。不要把整个构建缓存放进应用资源。

`cargo-tauri bundle --bundles nsis --config <test-config>` 针对已构建应用打包，不执行 Rust 编译；但会执行配置中的 `build.beforeBundleCommand`，应明确禁用不需要的 hook。现有 GNU host 构建位于 `CARGO_TARGET_DIR/release` 时，应使用同一 `RUSTUP_TOOLCHAIN=1.94.0-x86_64-pc-windows-gnu`、`CARGO_TARGET_DIR`，不额外传 `--target`（显式 target 会使期望产物路径增加 triple 子目录）。这是基于固定 `source/cli-bundle.rs` 代码与 CLI 帮助的路径判断，实际应用打包仍由独立报告验收。CLI 自身 MSVC 编译与应用 GNU 编译不要求相同。

固定 bundler 对主安装脚本调用 makensis 时明确传入 `-INPUTCHARSET UTF8 -OUTPUTCHARSET UTF8`。自定义 `.nsh` hook 仍建议采用 UTF-8 BOM，防止被 include 时的独立编码识别差异；本任务没有修改应用 hook。

NSIS 必需文件检查在固定 `source/nsis-mod.rs` 中；除 ZIP 的编译器、stubs、headers 外，还必须有指定路径的插件。NSIS 工具是 x86 编译器/Unicode 插件，并不表示生成的应用降为 x86。

## 明确的离线构建边界

`source/windows-util.rs` 的 `download_webview2_offline_installer` **先无条件对滚动微软 fwlink 发 HEAD 请求，得到 GUID 后才检查缓存**。该固定路径没有支持的本地安装器文件或固定 URL 参数。因此：预置缓存能避免重复下载安装器，但不能让未经修改的此版 CLI 完全离线运行 `offlineInstaller` 打包。最终用户断网安装与构建机离线构建是两件事；目前不宣称后者已经通过。

本轮原生 Tauri 测试包可执行的受控办法：运行准备脚本时加 `-VerifyWebviewRedirect`，HEAD 最终 URL 必须与 `webview2-installer.json` 中的固定 URL 完全一致，不一致就停止；再由打包方在同一轮命令前后核对缓存 SHA256，并核对生成 `installer.nsi` 的 `WEBVIEW2INSTALLERPATH` 指向同一个固定缓存文件。Tauri 自己仍会再做 HEAD，不能用脚本的一次检查掩盖竞态；脚本路径和缓存散列的事后核对不可省。不得以代理拦截或修改 CLI 二进制伪装支持。

真正完全离线重打包现有、已验明输入的 Tauri 生成 `installer.nsi` 时，理论上可调用固定 `makensis`，但还需要把 Tauri 已生成的脚本、语言文件、utils、资源路径等作为完整、可验证的构建成果保留；本次未将该手动再编译流程实现或验收，也未手写第二套安装器。

## 许可与未验证项

- Tauri CLI 与插件保留 MIT、Apache-2.0 原文；CLI 是构建工具，不应进入用户安装目录。CLI 的全部传递依赖许可证盘点尚未完成。
- NSIS 的 `COPYING` 包含 zlib/libpng、bzip2、CPL-1.0 以及 NSIS LZMA 链接例外；原 ZIP 内各组件专有 notices 未删改。最终安装器 notices 汇总及分发合规仍要单独复核。
- WebView2 使用独立清单与微软许可，不执行安装，也不把它重复复制到应用资源目录。2026-10-28 因微软滚动下载地址变化，重新取得并核验 Microsoft 签名后，将构建输入更新为文件版本 `1.3.303.7`、214884560 字节、SHA256 `1c401b327fbc7bb9731b4e350a2194f083cbc3ede46508d52e1cae6610a39bea`；旧输入保存在 `.build/webview2-input-20261024/`，新签名及来源记录保存在 `webview2-installer.json`。
- 这份记录仅证明固定工具输入可取得并校验；不表示安装包、应用业务、无开发环境依赖或干净 Windows 离线安装已经验收。

## 官方证据

- [固定 CLI release](https://github.com/tauri-apps/tauri/releases/tag/tauri-cli-v2.10.1)
- [固定 bundler NSIS 实现](https://github.com/tauri-apps/tauri/blob/9b17a7aeae9a83222ffe829aa4e2d8a5ba6bed8c/crates/tauri-bundler/src/bundle/windows/nsis/mod.rs)
- [固定 WebView2 下载实现](https://github.com/tauri-apps/tauri/blob/9b17a7aeae9a83222ffe829aa4e2d8a5ba6bed8c/crates/tauri-bundler/src/bundle/windows/util.rs)
- [固定 CLI 本地工具目录实现](https://github.com/tauri-apps/tauri/blob/9b17a7aeae9a83222ffe829aa4e2d8a5ba6bed8c/crates/tauri-cli/src/interface/mod.rs)
- [官方插件 release](https://github.com/tauri-apps/nsis-tauri-utils/releases/tag/nsis_tauri_utils-v0.5.3)
- [NSIS 工具 ZIP release](https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.11)
