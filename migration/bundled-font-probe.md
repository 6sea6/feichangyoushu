# 私有备用字体集合探针

`crates/desktop/src/font_probe.rs` 新增入口：

```rust
pub fn probe_bundled(fonts_directory: &std::path::Path)
    -> Result<serde_json::Value, String>
```

调用方传入绝对字体根目录，即包含 `noto-serif-sc/`、`liberation-serif/`、`stix-two-math/` 的 `resources/fonts`，再自行保存返回 JSON。例如开发源码目录为：

```rust
let report = font_probe::probe_bundled(std::path::Path::new(
    r"E:\实验\文1\crates\desktop\resources\fonts",
))?;
```

原 `probe()` 的系统字体报告及其字段语义保持不变。本入口仅访问三条固定相对路径，不枚举系统字体目录、不向 Windows 安装字体，也不依赖运行时下载。

## 验证链

固定文件名来自代码白名单，期望字节数与 SHA256 来自编译时内嵌的 `migration/font-assets.json`。启动时要求绝对目录，逐文件解析真实路径并检查仍在显式目录中，再核对长度与完整 SHA256。缺目录、缺文件、长度不符或同长度内容被改写，均在 DirectWrite 加载前返回错误；额外文件不会进入集合。

通过完整性检查后创建隔离 `IDWriteFactory5`，使用 `CreateFontSetBuilder` → `AddFontFile` → `CreateFontSet` → `CreateFontCollectionFromFontSet` 形成仅含三个 family 的私有集合。Factory5 及 builder API 已由 `windows=0.61.3` 的 `Win32_Graphics_DirectWrite` 覆盖；官方 `implement` 宏还需直接 `windows-core=0.61.2` 依赖，不以手写 COM vtable 替代。

每个基础样本先做 normal/Regular face 的逐码点覆盖检查，再在私有集合中测量布局。额外实现 `IDWriteTextRenderer`，让 `IDWriteTextLayout::Draw` 交付真实 glyph run；对 `run.fontFace` 通过私有集合 `GetFontFromFontFace` 反查实际 family，并验证与请求 family 相同、glyph index 不含 0、`fontEmSize=16DIP=12pt`。落到私有集合之外的 face 或其他 family 会返回错误。回调只记录排字信息，不将文字绘制到窗口、位图或 PDF，因此该项不是可见渲染验收。

`families[*].measurement` 保留 DIP/pt 布局宽高及换算；`glyph_run_family_verification=verified`、`glyph_runs[*]` 记录实际 run 证据。宽高为 `DWRITE_TEXT_METRICS` 的排版尺寸，不是可见墨迹边界，也未叠加显示器缩放。

## 基础通过与扩展缺字

三项基础样本为中文“数学课堂：勾股定理”、Latin“Math lesson: a2 + b2 = c2”、数学“x² + y² = z²; ∑ a”。三种 Regular 字体均已在本机独立测试中完成尺寸和实际 glyph run 核验，返回 `basic_measurement_status=passed`。

原扩展数学样本“x² + y² = z²; ∑ aᵢ”仍完整执行并保留在 `extended_coverage.requested_family_report`。锁定的 STIX Two Math 2.13 b171 缺少 `U+1D62`（Unicode 下标 ᵢ），该样本保持 `not_passed_missing_characters`，没有用系统字体替代后假报通过。`extended_coverage.subscript_i_coverage_by_bundled_family` 另记录三个捆绑 Regular face 各自对该码点的 `HasCharacter` 结果；即使存在其他 face 可覆盖，也尚未实现跨 family fallback 策略。

因此当前整体 `status=incomplete`、`fallback_probe_status=not_passed`、`font_release_gate=not_passed` 是预期结果，不能仅看基础通过就宣称完整替代已验收。完整公式排版、字体 MATH 表行为、真实 Latin 粗体/斜体、WebView2/Word/WPS/PDF 字体忠实性、实际导出嵌入及可见渲染仍按各自证据验收；本批只有 Regular，不能以合成粗斜体代替真实 face 通过。

## 已执行最小测试

2026-10-24 使用 GNU Rust 1.94 与既有锁定依赖独立类型检查并链接本模块测试，最终 **2 passed / 0 failed**：

1. 三个固定 family 的基础尺寸为正、`pt=DIP×0.75`、真实 run 属于私有集合且 family/12pt 一致，同时断言扩展 `U+1D62` 缺字和整体未通过状态保留。
2. 相对路径、缺失目录及临时副本被改写后的同长度 SHA256 不符均拒绝加载。篡改只发生在独立系统临时目录，原资源不写入；临时副本按明确路径清理。

未重复全工作区构建、题库导出或资源下载。这些结果属于本机 Windows 的 GNU 补充验证，不代表 MSVC 发行、干净 Windows 安装或原生应用渲染验收。

官方 API：[Factory5 字体集合 builder](https://learn.microsoft.com/en-us/windows/win32/api/dwrite_3/nf-dwrite_3-idwritefactory5-createfontsetbuilder)、[DrawGlyphRun 回调](https://learn.microsoft.com/en-us/windows/win32/api/dwrite/nf-dwrite-idwritetextrenderer-drawglyphrun)。
