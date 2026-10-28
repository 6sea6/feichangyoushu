# DOCX 备用字体嵌入原型

`docx_bytes_with_fonts(document, &ExportFonts)` 与 `write_docx_with_fonts(document, path, &ExportFonts)` 使用已选择的中文、Latin、数学字体。原接口委托默认宋体、Times New Roman、Cambria Math；默认模式没有复制或嵌入微软系统字体。

`Xml`携带三个字体名称，正文、样式、OMML、数学设置与页码分别引用对应名称，不对已生成XML或原题文字做全局字符串替换。入口调用 `ExportFonts::validate()`，只有固定SHA256通过的三份备用字体及许可文本能进入嵌入路径。字体名恰好出现在题干或标题中时仍按原文保留。

## Open XML 部件和混淆规则

规范依据是 [ECMA-376 Part 1 §17.8.1 Font Embedding](https://ecma-international.org/publications-and-standards/standards/ecma-376/)。Microsoft说明Word的混淆字体部件使用 `application/vnd.openxmlformats-officedocument.obfuscatedFont`，部件可以存TrueType或OpenType；正体字体通过fontTable中的embedRegular关系引用。[Microsoft Font Part说明](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/1663dabc-5d98-463f-889e-bcd9b77c3d34)、[EmbedRegularFont定义](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.wordprocessing.embedregularfont?view=openxml-3.0.1)。字节序另与 [LibreOffice实际DOCX导出实现](https://report.dev.libreoffice.org/sources/docxattributeoutput.cxx_2130.html) 交叉核对。

每个字体完整嵌入 `word/fonts/fontN.odttf`，并在 `word/fontTable.xml`、`word/_rels/fontTable.xml.rels`、文档关系和内容类型中声明；`w:subsetted=false`，不做字形裁剪。原OFL及notice合并文本放入独立 `word/font-licenses/fontN.txt`，以内部关系关联，正文不插入许可说明。只声明已提供的regular face，不把regular字节伪报成bold或italic face。

fontKey确定性派生为 `SHA256("math-bank-font-embedding-v1\0" + 原字体字节)` 的前16字节，设置UUIDv8及标准variant位，按GUID常规文本顺序写成带花括号的键。混淆时把该文本代表的16字节整体逆序，对字体前0–15和16–31字节分别XOR，其后全部字节直接写入ZIP。这里不能使用Windows/.NET GUID内存中的混合端序表示。原字体buffer保持不动，恢复时同样XOR即可逐字节还原。

固定向量使用GUID `001B70DC-AA60-4AD5-90EC-18A0948E1EAE`，逆序键为 `AE1E8E94A018EC90D54A60AADC701B00`，防止“生成和反解都用同一个错误字节序”而误通过。此GUID混淆是文件格式规则，不把它当成加密。

## 最小验证

GNU Rust 1.94.0离线定向命令通过3项：

```powershell
$env:PATH = 'C:\mingw64\bin;' + $env:PATH
$env:CARGO_TARGET_DIR = 'C:\codex_tmp\math-bank-rust-gnu'
rustup.exe run 1.94.0-x86_64-pc-windows-gnu cargo test -p math-bank-render --lib --test font_docx --locked --offline
```

- 1个固定GUID向量验证逆序与前32字节混淆的精确结果。
- 1个默认接口验证委托一致，fontTable记录三个首选名字且不嵌入系统字体。
- 1个实际备用字体集成验证三种XML字体角色、fontTable/关系/许可、完整字节反混淆一致、仅前32字节改变、混合首选/备用时只嵌所需字体、原题和输入字体不变，以及损坏字体拒绝且不发布任何目标或临时文件。

本测试通过表示包内结构、输入保护与编码正确；不等同于Word/WPS一定选择了包内字体。

## 实际软件边界

根任务另用WPS Office 12.1.0.29161打开 `qa/rust-migration/prototype-20261024/字体内嵌 DOCX/prototype.docx`，得到两页PDF，22个OMML可实际修改首个分式的1为z后另存，源DOCX SHA256不变。根任务已逐页检查生成的图片；本次未重复运行COM。真正Microsoft Word、无同名字体的干净Windows仍未验收。

WPS实际PDF字体描述出现NotoSerifSC-ExtraLight、CambriaMath及WPSEMBED1/2，并未完整对应所选Noto Serif SC Regular与STIX Two Math。机器本身已有Noto系统字体，WPSEMBED别名也不能直接证明原始family；因此只能确认WPS能打开、显示及编辑此嵌入文档，不能写成“三份备用字体在WPS均确实采用”。

Liberation Serif是TrueType，Noto Serif SC与STIX Two Math为CFF OpenType。三份完整字节与OpenXML关系均已验；CFF字形实际选用、系统同名字体干扰、数学MATH表、粗斜体合成和微软Word替代行为仍保留边界。当前不把字体转曲、截图或换成系统字体来掩盖该差异。

同样的备用字体经WebView2生成PDF，其描述名称为NotoSerifSC-Regular、STIXTwoMath-Regular、LiberationSerif，和选择相符。两种实际PDF均为两页、页码9pt居中；具体页面尺寸、位置、字体描述与媒体摘要见 `qa/rust-migration/prototype-20261024/font-actual-inspection.json`。
