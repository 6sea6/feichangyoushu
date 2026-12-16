# WebView2 离线安装器构建输入

2026-12-16 微软官方 x64 Evergreen Standalone 滚动链接已变化，重新解析到固定 Microsoft HTTPS 地址（`43207df9-e138-4c66-b6d4-73b5f82d6702`）、核验 Microsoft 有效代码签名后更新构建输入。官方链接为 `linkid=2124701`；没有使用第三方镜像。来源、签名、原许可、字节数见 `webview2-installer.json`。2026-10-28 的旧输入保留在 `.build/webview2-input-20261028/`。

- 当前文件为 295,406,344 字节，SHA256 `00e9d4b9a1fc262393234092f4aa5ec565479caed2801d2df01634a7429674eb`。
- 下载后及再次复核，Windows Authenticode 均为 `Valid`，签名人为 Microsoft Corporation；签名证书和时间戳指纹已记录。
- 安装器 PE `FileVersion` 是 **1.3.327.23**，不能把它当作内部 WebView2 Runtime 版本。未执行或解包安装器，内部 Runtime 版本与最低版本保持未知。已有原型实际运行的共享 Runtime 是 **150.0.4078.65**，不能因此宣布这个新安装器的运行结果通过。
- 完整原许可 API 响应及其中 Evergreen HTML 保存于 `vendor/webview2`。这仅保留许可证据，不等于应用安装协议、用户通知及所有再分发义务均已完成。
- 文件放在**构建输入**目录，不在 `crates/desktop/resources`。不会由当前 `build.rs` 复制进应用目录，避免把完整离线安装器同时装进应用、又嵌入 NSIS 导致重复体积。

## 可重复校验与获取

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File migration\fetch-webview2.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File migration\fetch-webview2.ps1 -Mode Download -VerifySignature
```

默认 `Verify` 仅核对本地固定文件的大小、SHA256 和 PE 文件版本，不请求下载或执行安装器。可选 `-VerifySignature` 调用 Windows 信任检查，证书信任/吊销检查是否联网由 Windows 决定，不把它当作零网络验收。

`Download` 仅在安装器缺失时按记录的**固定交付 URL**流式获取，不跟随新重定向，不读取滚动 fwlink 下载“最新版”。实际读入字节同时受锁定大小约束；大小、SHA256、固定签名证书全部通过后才无覆盖发布。失败清理仅删除本次随机临时文件；已有目标绝不覆盖。许可文件保留在源码交付中，不从可能变化的 API 自动刷新。微软移除固定地址时明确失败，须重新审计后人工修改清单。

## 尚未通过的发行门禁

个人候选包通过 `build-personal-installer.ps1 -Candidate` 构建；正式发行门禁继续保持。固定 Tauri CLI/bundler、缓存准备及生成 NSIS 脚本中的 Runtime 路径与 SHA256 均由该流程校验。Tauri `offlineInstaller` 仍先对滚动地址发 HEAD，构建时必须拒绝未记录的地址或文件变化；这不属于完全断网构建。实际安装包及哈希以对应输出目录的 `build-result.json` 为准。

还须在断网干净标准用户 Windows 中验证缺失 Runtime 时的安装、复用满足最低版本的现有 Runtime、应用与 PDF 共用运行时、升级/卸载和中文路径。未在本机执行安装器，没有更新现有 Runtime，不以“已下载”代替这些验收。
