# 备用字体实际验收缺口分析

2026-10-24。结论：**字体发行门禁仍未通过，但已排除“未写数学字体设置”“字体字节混淆错误”“WPS一概不接受CFF”这几种过宽归因。**现有证据确认WPS选择了另一份Noto字体，并且混用嵌入STIX与Cambria；为何作出该选择仍需最小真实软件对照。不能把这份只读结构审查写成修复完成。

## 审查范围

读取 `crates/render/src/fonts.rs`、`docx.rs`、`math.rs`、`html.rs` 和已有固定字体、DOCX、WPS另存副本及其PDF，没有启动COM、生成新DOCX/PDF、转换或安装字体，也没有访问正式 `data`。读取的6个输入文件在探针前后完整SHA256相同。

可重复探针为 `qa/rust-migration/inspect-font-gaps.py`，证据为 `qa/rust-migration/prototype-20261024/font-gap-structural-evidence.json`。使用工作区依赖工具返回的Python、pypdf 6.10.0和pdfplumber 0.11.9。该Python包不含fontTools，故探针只用标准库检查已知可信SFNT的name、OS/2、Unicode cmap格式4/12及表摘要；它不是通用字体校验器或排字器。只读代码不会把提取到的字体写入文件。

复验时传入一个尚不存在的绝对JSON输出路径：

```powershell
& 'C:\Users\MSI-NB\.cache\codex-runtimes\codex-primary-runtime\dependencies\python\python.exe' `
  'E:\实验\文1\qa\rust-migration\inspect-font-gaps.py' `
  'E:\实验\文1\qa\rust-migration\prototype-20261024\font-gap-repeat.json'
```

## 已证实的输入与Open XML事实

- 源DOCX三个fontTable记录与完整反混淆后的字体SHA256分别精确对应固定Noto Serif SC Regular 2.003、Liberation Serif Regular 2.1.5、STIX Two Math Regular 2.13 b171。三者OS/2 `fsType=0`，不存在“只有预览打印权而不能编辑”标志；均为weight 400。许可全文仍以项目已锁定的OFL/notice为准，不能只靠这个位代替许可审查。[OpenType OS/2 fsType规范](https://learn.microsoft.com/en-us/typography/opentype/spec/os2#fstype)
- `word/settings.xml`确实有 `m:mathPr/m:mathFont m:val="STIX Two Math"`；源文档57个带字体声明的OMML run均有ascii/hAnsi=STIX Two Math、eastAsia=Noto Serif SC。设置部件关系存在，不能把后续Cambria归咎于忘记mathFont。规范明确mathFont指定文档默认数学字体；但写入它不等于任意软件一定按期望执行。[Microsoft mathFont说明](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.math.mathfont?view=openxml-3.0.1)
- 使用 `application/vnd.openxmlformats-officedocument.obfuscatedFont`、fontTable关系、embedRegular、完整字体及前32字节GUID混淆。Open XML允许相应部件采用TrueType或OpenType，不是只有.ttf才合规。[Microsoft Font Part说明](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/1663dabc-5d98-463f-889e-bcd9b77c3d34)
- 当前只嵌regular，未把同一字节伪报为bold/italic。标题 `w:b`、正文变量 `w:i` 与数学 `m:sty` 不全是同一问题：数学字体可在一个regular face内含数学斜体字符与MATH表；正文Latin真粗斜体仍需独立face或明确且真实验收的策略，不能因公式有斜体就宣布正文斜体通过。

## WPS的替代发生在哪里

输入为已有 `字体内嵌 DOCX/prototype.docx`，WPS 12.1.0.29161既有PDF SHA256为 `5e87cb2051f066077bf3e40dfd83814fae9b1f73f80ddc3971aed999d062d38b`。本次没有重新渲染，沿用此前两页实际目视记录，不增加视觉验收结论。

| 观察 | 本次证据 | 可以得出的结论 |
| --- | --- | --- |
| 中文使用NotoSerifSC-ExtraLight | PDF的490个可提取中文/中文标点字符均分配给该描述符，不只是粗体标题。WPS另存副本fontTable的Noto部件为TrueType可变字体，name版本 `2.02;241114204558;non-release`，typographic subfamily=ExtraLight、weight=200，含fvar/gvar/HVAR/STAT表 | 这不是包内2.003静态CFF Regular/400原字节；确有选用不同face，而非仅PDF字串标签改名。与已有系统同family字体相互影响的解释相符，但不能从该证据确定字体具体加载路径或WPS选择顺序 |
| WPSEMBED2 | PDF字体流是CFF OpenType，版本2.13 b171；与包内STIX逐表比对，CFF、MATH、cmap、GDEF、GPOS、GSUB、OS/2、hhea、hmtx、maxp、post和DSIG完全相同，仅head与name表不同 | 这份别名确定对应固定STIX的原始轮廓、字形映射及数学布局表，不是未知默认字体。pdfplumber将40个可提取字符归到该别名；因此“WPS完全不加载嵌入CFF”不成立 |
| CambriaMath | PDF另有CambriaMath字体流，现有解析器归到其下的27条字符记录文本为空；WPS另存副本也加入Cambria Math字体部件 | 的确存在混用，不能由空的文本映射准确断定27条都是什么字形、是否专属变量/伸缩部件。不能据此声称全部公式都换成Cambria，也不能声称数学已完全采用STIX |
| WPSEMBED1 | PDF记录Latin、数字和页码，共90个可提取字符；其子集TrueType流已去除name/cmap等表 | 不能仅凭别名恢复完整来源。本次不把它冒称为精确通过的Liberation逐字形审计 |

WPS另存副本还自动嵌入了Wingdings、Arial、Courier New、Symbol、Calibri、Cambria等本机字体。这是开发机WPS保存行为，不是Rust生成器输出，也不是许可已允许项目再分发这些字体的证据。该另存成果及本次提取信息只保留在QA，不应加入应用资源或发行样例包。

## 尚不能确认的根因

1. **中文选择机制**：可证明WPS选用了不同Noto，不能区分它优先使用系统同family、对该CJK CFF的嵌入加载局限、字体缓存或字体元数据匹配行为。只添加charset/panose等猜测字段而不做真实对照，不能作为根因修复；更不能删除用户系统字体作验收。
2. **数学混用机制**：当前已声明默认mathFont且STIX MATH/CFF表未损坏。缺少逐glyph运行证据，不能在“WPS数学样式/控制属性处理”“某些字符/伸缩结构fallback”“嵌入face的数学排字选择”之间下结论。当前文本提取对Cambria的空映射不能当缺字或不可见的证明。
3. **Word行为**：没有真正Microsoft Word运行证据。WPS COM返回application_name=Microsoft Word不等于实际Word；既有application_path指向WPS。也没有无同名系统字体的干净Windows证据。

## U+1D62与通用策略

固定文件cmap与已有DirectWrite `HasCharacter` 独立结果一致：

| 固定Regular face | U+1D62 下标ᵢ | 字形ID |
| --- | --- | --- |
| Noto Serif SC | 无 | 0 |
| Liberation Serif | 有 | 1410 |
| STIX Two Math | 无 | 0 |

因此单一STIX扩展样本失败不是文件损坏，也不必马上增加第四份字体。当前三个捆绑face的集合已有覆盖，但跨face选择尚未实现，不应将探针改为静默用系统字体后标记通过。

建议下一步在公共排字/字体选择层实现角色与字形覆盖解析：中文、Latin、数学仍优先选本角色字体；缺字才按固定有序、受哈希校验的捆绑候选查找，并让DirectWrite测量、HTML/PDF和DOCX引用同一个选择结果。按合字/组合字符簇保持上下文，不按题号、ID或样本内容分支，也不扫描整机字体目录。若一个簇无离线候选，输出可定位警告或拒绝发布，不能悄悄依赖未知系统字体。

对于已经是Unicode字符的ᵢ，只改变导出副本的字体run，不自动把它改写成新数学下标结构；正文可能确实引用这个字符。原有 `<msub><mi>a</mi><mi>i</mi></msub>` 则继续使用语义下标，不能因表面相似与ᵢ混同。两者的结构、基线与缩放应分别测试。没有增加逐题布局表，也不修改存储正文或已批准素材。

## 最小后续真实软件验收

不重复全库。先冻结一个短合成样本，覆盖中文regular/标题bold、Latin regular/italic、数学正斜体、分式/根式/伸缩括号/矩阵、原字符ᵢ与结构下标各一项，保留一页或必要的两页。

1. **一次原样对照**：在没有同family Noto/STIX/Liberation系统字体的干净Windows用户环境中，用既有WPS版本打开原始嵌入DOCX，输出PDF、编辑新字符后另存副本并重开。记录实际font stream/表摘要、肉眼字形与间距、OMML编辑结果。原源DOCX和固定字体SHA必须不变。这样优先区分同名系统face干扰，不在正式开发机卸字体。
2. **按结果只加一类诊断**：若中文仍替代，制作只增加由原字体真实元数据派生的charset/panose/signature的独立诊断副本，其他内容/字节保持不变，比较真实软件选择；若数学仍混用，优先比较同一短公式的显式数学控制属性而不是批量换字体。只有复现与改善吻合才合入公共生成器。不能先把字体转曲、截图或转格式当成已解决。
3. **第二软件单次**：有真正Microsoft Word后，用同一冻结短样本做打开、编辑并重开；记录精确版本。没有环境就保留“未测试”，不可把WPS通过扩写成Word通过。
4. **resolver最小新增验收**：实现后只新增ᵢ覆盖、结构下标、无法覆盖的字符簇、原有math family保持及更换题目身份不影响选择的用例；在上面真实软件样本中完整走公共导出入口。不因单个U+1D62通过就标记全部字体门禁通过。

本记录没有产品修改或新增安装，字体与最终离线发行验收状态继续保持未通过。
