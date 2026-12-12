# T111 Wave 2 验收

2026-12-12，三包开发工作区。所有真实题数据验证在 F 盘 t111_verify 副本完成。

## 改动与证据

- H　题目编辑保留旧值引用，除元数据白名单外逐字段精确比较，同时检查文档、几何行存在。保留检索刷新、题图与目录更新，复用 SQL 语句。新增显式只读 Workspace::check_projection_integrity。真实库 2,160 题，索引、目录、文档、几何各 2,160 行，倒排 53,687 行，公式与角色各 10,737 行，SQLite 完整性通过。真实 Q761 改备注后 12 张投影表与重建双向 EXCEPT 零差异。合成题分别编辑元数据及含公式和图片的正文，文档更新触发次数为 0、1，12 表分别与重建一致。
- H　隔离 SQLite 内存实验重放 53,687 行及覆盖索引。普通表与 WITHOUT ROWID 分别占 732、418 页，单次插入 122、96 ms，逐题查询 28、50 ms。单轮微测存在波动且读写收益不一致，保留原 schema。
- J　连接代际与 data_version 共同控制证据复用。单次请求按候选、是否过滤分问和自动模式缓存判定。离线使用领域与模型倒排、词项并集和有界堆。全库 2,064 个有效来源共 20,640 个 top-10 结果，与 Q896、Q761、Q923、Q2、Q547、Q1009 的完整推荐 JSON 合并，改造前后字节相同，SHA-256 为 3f0c37a8d841cb0a7858c4945a452a21a1fec10de2e875f4e152f5cc39749972。线上样本含 1 道几何和 5 道代数，线上全库未逐题比对。拒绝和隔离另由回归测试覆盖。
- K　目录按 256 个 ID 批读并按请求顺序去重，单组下载借用原输入，首页和作答区复用解析树。覆盖跨块重复与缺失 ID、题篮、试卷分段、多页、图注和替换标识。
- M　沿用原有常数时间预算维护，增加溢出保护及累计命中、未命中、逐出统计。完整字体摘要随共享字体加载，已验证尺寸按字节哈希、完整文件名和验证版本复用。布局、预览和打印缓存先释放锁。DOCX 同目录临时文件流式写 ZIP 后回读摘要并原子发布。课堂资源直接追加到最终字符串。
- N　隐藏窗由守卫关闭，100 ms 轮询取消，回调持有临时目录。PDFium 文件验证、队列与响应限时，缺少矢量映射时报错。新增布局末段与复用题数、转换累计计数、文件数、交互导出排队与取输入、PDF 分段耗时。新增观测字段只含聚合值。

## 隔离导出

以上六题组成教师题篮，含 SVG、WebP、多页与公式。通过隐藏原生导出服务生成三种文件。

|格式|检查结果|
|---|---|
|DOCX|1,333,981 字节，20 个 ZIP 条目 CRC 和 XML 解析通过，8 个媒体、8 个图宽节点、157 个 OMML 公式、6 处解析。单测对比流式和内存版全部解压成员。|
|PDF|498,484 字节，PDFium 通过，打印 HTML 含 6 个 SVG 与 2 个 PNG，6 个矢量映射。排队、建窗、就绪、打印、后处理、验证、发布分别为 0、416、264、415、376、1、3 ms。|
|HTML|2,511,877 字节，布局检查 93 页通过，未解析 /assets/ 为 0。|

导出服务实测覆盖布局末段、转换统计与 PDF 七段耗时。直接调用诊断入口未经过交互式文件选择和任务排队。取消测试模拟延迟回调与下一次请求，未对真实 WebView2 强制延迟或统计取消后的窗口数量。未做 WPS 实排或全库逐文件视觉对照。末次增加的回放计数与 PDF 页数未在该批诊断文件中复测。

PDF 另外通过 PyMuPDF 逐页缩略渲染检查，共 3 页，图形路径对象数分别为 22、38、20，位图对象数分别为 0、0、2。题图、教师解析、公式可见。

## 最终结果

首轮并行对照期间文档测试找不到共享依赖。结束对照编译后，单独使用 Invoke-GnuWorkspace 运行 cargo test --locked --offline --workspace -j 5 --no-fail-fast，721 通过，0 失败，18 个显式忽略，含三个包的文档测试阶段，零警告。migration/run-dev.ps1 -Build -Check 退出 0，零警告，无安装包。另行运行的真实库比较与隐藏导出不计入 721。

正式库 bank.sqlite3 前后 SHA-256 均为 3a5087326d46d9ae2c2ba33fec81bb94d9c7dc7ae2742a4b281b803b29619655。1,061 个资产与初始副本的相对路径和内容摘要合并值相同，为 0b1f574d294fb89ade00d4297c1d0b541e1d2cfee9f2a4afe86e4117b6192c4b。F 盘 t111_verify 已清理，Test-Path 返回 False。

## 文件范围

- crates/core/src 下的 projection.rs、workspace.rs、practice_matching.rs、retrieval.rs、retrieval/cache.rs、retrieval/candidates.rs、export_input.rs、answer_slots.rs、print_content/join.rs、print_content/prepare.rs、output.rs，另有 crates/core/tests/export_input.rs。
- crates/desktop/src 下的 export_service.rs、print_fonts.rs、pdf.rs。
- crates/render/src 下的 lib.rs、docx.rs、classroom/engine.rs、layout_engine.rs、original_pdf.rs。
