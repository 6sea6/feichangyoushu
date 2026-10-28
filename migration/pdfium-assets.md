# 锁定的 PDFium 原型资产

本资产用于原 PDF 的可读性检查；重排PDF仍由WebView2生成。没有携带Chromium浏览器、V8或XFA，没有安装系统组件或读取正式题库。

`pdfium-render` 官方README推荐原生动态库可从 bblanchon/pdfium-binaries 获取，且0.9.4的明确API feature包含 `pdfium_7881`。本次锁定第三方构建项目的 `chromium/7881`，不使用其浮动latest链接。[官方绑定说明](https://github.com/ajrcarey/pdfium-render/blob/6cee8b9a3951832ac0ff62ce4c32800278001cb8/README.md)、[明确发行页](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium/7881)。该二进制构建项目不是Google官方二进制分发，来源身份按实际记录。

| 项目 | 固定值 |
| --- | --- |
| PDFium版本 | 151.0.7881.0，由归档原始VERSION读取 |
| 发布tag | chromium/7881 |
| 二进制打包仓库commit | 867b3ecc32163d715e84708c51fae5f031254985 |
| 对应Rust绑定 | pdfium-render =0.9.4，关闭默认features，仅显式pdfium_7881 API |
| Rust crate来源commit | 6cee8b9a3951832ac0ff62ce4c32800278001cb8，取自0.9.4原始.cargo_vcs_info.json |
| 归档 | pdfium-win-x64.tgz，3,733,154字节 |
| 归档SHA256 | 73cc0de638ac2095e7445bf56a38200a5b7c7ca0e9f4ba144598f2457377ac08 |
| DLL | crates/desktop/resources/pdfium/pdfium.dll，7,211,520字节 |
| DLL SHA256 | 79d4676b656cfb1abcea88f9ade3b4b0826c5200382db5f4ec72a636c598c118 |
| DLL架构 | PE32+，Machine=0x8664 AMD64，DLL标志存在 |
| 导入依赖 | KERNEL32.dll、ADVAPI32.dll、GDI32.dll、USER32.dll |

下载URL固定为 [pdfium-win-x64.tgz](https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/7881/pdfium-win-x64.tgz)。实际归档SHA256与GitHub发布资产digest逐字一致。归档在内存校验后只提取DLL、原LICENSE、全部licenses文件、VERSION和args.gn，不保留重复压缩包，不提取头文件/导入库。`args.gn`确认非debug、standalone、x64/win、V8=false、XFA=false。

完整逐文件字节数与SHA256在 `pdfium-assets.json`；`resources/pdfium/provenance/release.json`与`tag.json`保存原始GitHub元数据。此处的commit属于二进制打包仓库，不能误称PDFium源代码commit；发布说明只声明构建自PDFium的 `chromium/7881` 分支，归档没有另给可独立确定的精确PDFium源commit。

## 许可证和再分发材料

归档原始 `LICENSE` 为打包项目MIT许可，并明确要求保留 `licenses/` 里的第三方许可。15份随包notice均原字节保存，包括PDFium BSD-3-Clause、Abseil、simdutf、LLVM libc、FreeType、zlib、libjpeg-turbo两份、fast_float、AGG、OpenJPEG、ICU、libtiff、libpng和lcms。最终安装包应带主LICENSE及整个notice目录，不得只写一个“PDFium使用BSD”代替全部声明。

另保留 `pdfium-render` 0.9.4原始202字节LICENSE.md，它声明MIT或Apache-2.0任选；这份crate原notice只引用完整许可正文，不代表已完成整个Rust依赖许可集合。最终发行的依赖许可、必要完整许可正文/署名与安装包告知方式仍需统一复核，本资产清单保持 `release_approval=pending`。

上游还有 [pdfium-attestation.json](https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/7881/pdfium-attestation.json)；保存该文件时网络超时，本次不声称已保存或验证Sigstore签名。已完成的是HTTPS明确发布tag、GitHub资产digest、实际归档及DLL逐字节摘要核对。

## 最小开发验证

使用开发机Python ctypes从固定绝对路径加载DLL，Windows搜索标志为 `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`，不搜索任意当前目录/PATH。仅调用FPDF初始化、内存加载、页数、页面大小和关闭函数：

- 436字节合成单页PDF加载成功，页数1，页面可加载，尺寸约595.28×841.89pt。
- 12字节损坏输入与18字节截断PDF头均被拒绝，FPDF错误码3。
- 三组输入buffer在调用前后SHA256一致，没有修改原PDF字节；初始化和页面/文档生命周期均结束。

原始输入摘要和返回值写在资产JSON的 `development_probe`。这只能证明指定DLL在本开发机可加载及基本C接口行为，不代表Rust绑定、专用工作线程、资源定位、异常恢复或干净Windows安装已通过。Python仅是开发探针，不新增应用运行依赖；Rust线程与业务接线由desktop实现另行验证。

## 构建和安装接线边界

运行时必须只从应用固定目录解析该DLL并复核预期版本/摘要，不回退系统PDFium；原PDF仍按原始字节校验、存储和还原。锁定版本的RustAPI feature与DLL版本必须成对更新。应用分发至少包含DLL、原主LICENSE、全部第三方notice及可追溯版本信息；provenance中的API响应是开发证据，可不作为运行依赖打包。

DLL大小只是PDFium一项组件，不能作为完整安装包或应用总体大小；NSIS、WebView2离线安装器、字体与最终再分发告知仍由发行阶段统一验收。本次没有修改Rust源码、Cargo配置、其他报告、正式数据或既有导出。
