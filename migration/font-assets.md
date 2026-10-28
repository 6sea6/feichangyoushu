# 离线备用字体资源

本批仅准备三种已获用户授权随包的静态 Regular 字体及原始许可证，位于 `crates/desktop/resources/fonts/`。没有安装到 Windows、修改系统字体设置或复制微软字体，也没有更改字体二进制、转换格式或再次裁字。程序私有字体集合、WebView2 `@font-face`、Tauri 资源打包及 PDF/DOCX 字体嵌入尚待接线和验收；资源下载成功不表示备用字体渲染通过。

| 实际 family | 实际文件版本 | 上游锁定 tag | 文件 | 字节 |
|---|---|---|---|---:|
| Noto Serif SC | Version 2.003;hotconv 1.1.1;makeotfexe 2.6.0 | Serif2.003 | `noto-serif-sc/NotoSerifSC-Regular.otf` | 11,625,800 |
| Liberation Serif | Version 2.1.5 | 2.1.5 | `liberation-serif/LiberationSerif-Regular.ttf` | 393,576 |
| STIX Two Math | Version 2.13 b171 | v2.13b171 | `stix-two-math/STIXTwoMath-Regular.otf` | 838,652 |

三个字体二进制共 12,858,028 字节。仅包含 Regular，其他字重/斜体与其合成行为尚待评估。Noto 文件是上游完整发布的简体中文区域版 OTF（官方目录名为 `SubsetOTF/SC`），实际 family 是 `Noto Serif SC`；不是覆盖所有语言/Unicode 的保证，也不是按当前样本定制裁字。整个字体文件在本地，无运行时 CDN 下载或联网分片依赖。

## 固定来源

- Noto：[官方 Serif2.003](https://github.com/notofonts/noto-cjk/tree/Serif2.003)，commit `9b0f1436e455d902de067a2501422e5dc71ad16b`。字体与原 `Serif/LICENSE` 均从该 commit 的官方 raw URL 获取。字体内嵌版权保留，并在相邻 `NOTICE.txt` 中提供可读副本；该 notice 是本项目摘录，原 LICENSE 文件未修改。
- Liberation：[官方 2.1.5 发布页](https://github.com/liberationfonts/liberation-fonts/releases/tag/2.1.5)，tag 指向 `4b0192046158094654e865245832c66d2104219e`。使用该发布页明确链接的 `liberation-fonts-ttf-2.1.5.tar.gz`，固定附件 ID `7261482`；SHA256 为 `7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0`，2,385,008 字节。仅提取原 `LiberationSerif-Regular.ttf`、`LICENSE`、`AUTHORS`；未重建字体。这里记录的是上游发布附件与源码 tag 的关联，不声称已从源码复现相同二进制。原压缩包不随资源保留。
- STIX：[官方 v2.13b171](https://github.com/stipub/stixfonts/tree/v2.13b171)，commit `744a22a4dd626cd14d75728aef34fc8ad7c85db0`。使用该 commit 的原 `fonts/static_otf/STIXTwoMath-Regular.otf`、`OFL.txt` 和 `TRADEMARKS.txt`。

下载前已核实以上 tag 到完整 commit 的映射；下载 URL 使用固定 commit 或固定发布附件，不使用浮动 `main/master/latest`。逐文件原始字节数、SHA256、来源 URL、版本及许可证位于 [`font-assets.json`](font-assets.json)。

## 许可证据与分发条件

三种文件保存的上游许可证及字体内嵌 name ID 13 均声明 SIL Open Font License 1.1；三种字体的 OS/2 `fsType` 都为 `0`，未设置受限嵌入位。上游 OFL 文本明确允许满足条件的随软件分发和嵌入；保存的原始许可文本是实际授权依据，`fsType=0` 仅是二进制辅助证据。

随软件分发时须保留字体自己的 OFL、版权及相关声明；字体不能单独售卖，不能将字体重许可为本程序的许可证，修改版须遵守保留名称条件，不得借作者/权利人名称宣传修改版。原件保留原名称：Liberation 许可列出 Arimo、Tinos、Cousine、Liberation 保留名称；STIX 的该版 OFL 列出 `TM Math`，并另保留原商标声明。Noto 的保存 LICENSE 未在开头指定保留字体名；本项目没有据此改名或主张商标权。

这些证据支持本批未修改资源在 OFL 条件下随包和嵌入的许可范围；实际发行安装包中声明是否可读、导出时的子集/嵌入实现、完整公式兼容以及原生软件表现仍为待验，不能用本批资源准备代替验收。

## 本次最小验证

2026-10-24 仅检查本批资源：确认字体为有效 sfnt，目录中的每个表都在文件边界内；读取 name 表核对 family/Regular/版本/版权/许可；读取 OS/2 `fsType=0`；确认无 `fvar`（静态字体），STIX 含 `MATH` 表；按清单复核逐文件字节数和 SHA256。Noto 字体 Git blob SHA1 与官方固定 ref 元数据相符。

Liberation 的 `head.fontRevision` 是 `2.0999908447265625`，而 name ID 5 明确是 `Version 2.1.5`，二者分别记录，不能把前者改写成发行版本。Noto/STIX 的定点 `head` 数值同样原样记录。未进行系统安装、全工作区重构建、题库导出、glyph run 渲染或字体嵌入测试。正式 `data` 和外部原资料未涉及。
