# DirectWrite 字体探针

入口为 `crates/desktop/src/font_probe.rs` 的 `pub fn probe() -> Result<serde_json::Value, String>`。调用方负责保存 JSON；本模块不读取题库、不创建工作区、不写正式 `data`，也不扫描整机字体目录或复制字体。仅使用 DirectWrite 系统字体集合，按以下六个明确的 family 名称执行 `FindFamilyName`：

| 用途 | 首选 family | 备用 family | 12pt 样本 |
|---|---|---|---|
| 中文正文 | 宋体 | Noto Serif SC | 数学课堂：勾股定理 |
| Latin 正文 | Times New Roman | Liberation Serif | Math lesson: a2 + b2 = c2 |
| 数学字符 | Cambria Math | STIX Two Math | x² + y² = z²; ∑ aᵢ |

名称匹配不以 `CreateTextFormat` 成功作为存在证据。只有 `FindFamilyName` 的 `exists=true` 才读取命中的 `IDWriteFontFamily`，报告其实际 family 本地化名称和优先英文名；不存在时保留 `actual_family=null`、`measurement=null` 及 `not_passed_missing_family`，不会用其他系统字体的宽高冒充该 family。英文名不可用时采用该 family 的首个本地化名称。

## 尺寸与状态

每个已存在的 family 查询 normal weight/style/stretch 的 `GetFirstMatchingFont`，报告实际 face 名称、weight/style/stretch 与 simulations。测量前逐码点调用 `HasCharacter`；缺字时列出 `U+XXXX` 并停止该样本测量，状态为 `not_passed_missing_characters`。

测量使用显式系统集合和原查询 family 创建 `IDWriteTextFormat`，关闭自动换行；对短样本调用 `CreateTextLayout` 与 `GetMetrics`，要求宽高有限且为正、单行。`DWRITE_TEXT_METRICS` 的 DIP 是 1/96 英寸，pt 是 1/72 英寸，因此 `12pt = 16DIP`，`width_pt = width_dip × 72/96`，高度同理；不叠加当前显示器 DPI 缩放。报告的是排版宽高，宽度不含尾随空格；另记录包含尾随空格的宽度。高度包含字体默认行高，不能理解成字形可见墨迹边界。

`status=measured` 仅表示六个指定样本得到有效尺寸。任何备用 family 缺失或样本缺字，`fallback_probe_status=not_passed`；全部测得也只成为 `measured_approval_pending`。`font_release_gate` 始终是 `not_passed`，许可审查保持 `pending`，字体嵌入为 `not_implemented`，WebView2 集成为 `pending`。

这不是完整字体兼容验收：尚未核对逐 glyph run 的实际 family、字体文件来源/哈希/版本、许可与再分发/嵌入权、可变字体、粗斜体、数学 MATH 表及公式伸缩、完整题目字符集、WebView2/Word/PDF 的同尺寸表现。`actual_family` 指集合查询命中的 family，不声称全部渲染 glyph run 已被检查。数学样本仅是普通行内 Unicode 文字，不代表完成公式排版或 Cambria Math 替代。

## 最小验证

集成后只需调用一次探针，检查六个 family 报告完整、命中名可追溯、已有 family 的样本尺寸为正、`12pt=16DIP` 与 `pt=DIP×0.75`、缺失备用 family 导致明确未通过，并保留原始 JSON。无需全量题库重导出。随后排版链路需通过正常导出入口另做实际文件渲染验收；本探针不能替代该项。

模块 API 签名已按本机缓存的 `windows=0.61.3` 官方绑定核对：`DWriteCreateFactory<IDWriteFactory>`、`GetSystemFontCollection`、`FindFamilyName`、`GetFontFamily`、`GetFamilyNames`、`GetFirstMatchingFont`、`HasCharacter`、`CreateTextFormat`、`CreateTextLayout`、`GetMetrics`。2026-10-24 使用 GNU Rust 1.94 与既有锁定依赖完成独立 `rustc --emit metadata` 类型检查，不重复构建整个工作区；该检查没有链接或实际调用 DirectWrite。CLI 集成、实际调用和 JSON 验收结果由集成记录补充。

官方定义：[FindFamilyName](https://learn.microsoft.com/en-us/windows/win32/api/dwrite/nf-dwrite-idwritefontcollection-findfamilyname)、[CreateTextFormat 的 DIP 字号](https://learn.microsoft.com/en-us/windows/win32/api/dwrite/nf-dwrite-idwritefactory-createtextformat)、[DWRITE_TEXT_METRICS](https://learn.microsoft.com/en-us/windows/win32/api/dwrite/ns-dwrite-dwrite_text_metrics)。
