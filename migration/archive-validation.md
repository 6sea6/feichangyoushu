# ZIP 安全读取基础验收

状态：仅供后续课程包/备份暂存校验复用，**没有启用正式课程导入或备份恢复**。容器层不证明 manifest、HTML、图片、数据库、原稿或引用关系有效，不替代语义允许列表、冲突基线与恢复事务。

## API 与输入保护

实现为 `crates/core/src/archive.rs`，固定使用 `zip = 4.6.1`，关闭默认功能，仅启用 deflate。没有自行实现解压算法。

```rust
AbsoluteFile::open(absolute_path) -> Result<AbsoluteFile, ArchiveError>
extract_to_new_directory(
    input: &mut AbsoluteFile,
    destination: &Path,
    limits: ArchiveLimits,
    is_cancelled: impl FnMut() -> bool,
) -> Result<ArchiveSummary, ArchiveError>
```

- 输入、目标须为绝对路径，不接受 `..`。目标目录必须全新，父目录须已存在；不覆盖已有目标或文件。返回每个文件相对路径、实际字节数及实际累计展开字节数。
- Windows 输入文件及逐级目录均拒绝符号链接、联接和重解析点；持有只读/禁止写入与删除共享的句柄至操作结束，避免预检后替换输入。该防替换保证针对首版目标 Windows，不据此声明其他平台等效。
- 读取和解压不改动 ZIP 字节。不经 IPC/base64，不按条目声明大小分配整文件；64 KiB 缓冲逐块写入本次新建目录。
- 失败/取消只清理本次目录，既有目标不删除。清理失败返回包含原错误与清理错误的明确结果，不把中间文件当成功。取消是协作检查，不中断正在执行的单次系统读取/写入。

## 旧限制与新增防护边界

| 限制 | 课程默认 | 备份默认 | 来源 |
|---|---:|---:|---|
| ZIP 输入字节 | 512 MiB | 不额外设输入上限 | 旧课程入口 `backend/main.py:289`；旧恢复没有输入上限 |
| 实际累计展开字节 | 2 GiB | 4 GiB | 旧课程 `backend/course_package.py:318`、旧恢复 `backend/main.py:387` 原先只累计声明尺寸；新版改为流式实际计数 |
| 条目数 | 100,000 | 100,000 | 新增可配置安全边界 |
| 中央目录字节 | 64 MiB | 64 MiB | 新增可配置安全边界 |
| ZIP64 结束记录总字节 | 64 MiB | 64 MiB | 与目录共用单项上限；新增安全边界，防止库完整分配扩展区 |
| 单路径 UTF-8 字节 | 4096 | 4096 | 新增可配置安全边界 |
| 路径层级 | 64 | 64 | 新增可配置安全边界 |
| 规范路径索引预算 | 64 MiB | 64 MiB | 新增逻辑预算，逐新前缀累计 `256 + 2 × casefold字节数 + 原前缀字节数`；不是实测进程峰值 |

`ArchiveLimits::course()` / `backup()` 提供默认值，所有字段可注入小值测试。元数据上限不是旧 v2/v1 协议已有约束，后续导入界面须明确报告超限原因；不能声称任何旧 ZIP 都已兼容。

逐文件读到真实 EOF 才接受，ZIP 库负责解压与 CRC；实际累计超过限制时最多额外读一个字节即拒绝。完成后逐条核对实际尺寸与声明尺寸，不能用伪造尺寸和“前缀 CRC”隐藏后续解压流。

## 路径、格式与历史兼容

- 拒绝重复原始路径、Unicode 15 casefold 冲突、目录前缀大小写冲突、文件/目录身份冲突、反斜杠、绝对路径、盘符、ADS、越界、尾点/尾空格、Windows 保留名、控制字符。合法 UTF-8 中文及内部空格可用。
- 原始名称须为 ASCII 或有效 UTF-8；非 ASCII CP437 名称不支持。非 ASCII 文件名还须与库按标志/Unicode extra 得到的名称一致，不静默修复或改名。现有课程/备份素材及原稿协议名为 ASCII 哈希路径，因此不受 CP437 限制影响。
- **显式目录条目如 `assets/` 拒绝**，合法文件所需父目录由暂存写入器创建。旧课程 `backend/course_package.py:26` 的完整资产/原稿文件正则及 `:317` 的路径白名单已拒绝目录条目；旧备份 `backend/main.py:389` 同样只允许 manifest、数据库和哈希文件。旧写入器 `backend/course_package.py:176`、`backend/main.py:366` 仅写文件。因此不是删掉旧有效入口的目录支持；通用 ZIP 工具产生的含显式目录 ZIP 仍不受支持。
- 只接受 Stored / Deflated、未加密的常规文件；拒绝 Unix symlink/特殊类型、多卷、结构越界、条目压缩区域重叠和 local/central 名称、标志、压缩方法不一致。
- 支持通过边界校验的 ZIP64，不笼统拒绝 ZIP64。结束记录及注释须精确终止于 EOF，中央目录须精确衔接结束记录；不接受尾随垃圾、依赖自动偏移猜测的自解压 ZIP。这些是当前读取器的明确容器边界，不冒充完整语义校验。

## EOCD 预检与库回退封闭

`zip 4.6.1` 会在选中目录解析失败时回退搜索更早 EOCD（`src/read.rs` 的 `get_metadata`）。仅在库返回后比较目录起点/数量不够：旧候选目录可能已触发未受预检约束的分配。库还允许 EOCD 注释结束于 EOF 之前，因此注释内的伪候选也须封闭。

本实现分两相：

1. 自有有界元数据预检定位精确 EOF 的 EOCD/ZIP64，验证磁盘、目录/条目边界、数量、路径、重复身份和可配置限额；不解压。对 ZIP64 扩展区在交给库前限制长度。
2. `VerifiedZipReader` 在 `ZipArchive::with_config` 构建期间仅给初始签名扫描呈现已选 EOCD 的签名，其余扫描字节为零；扫描不是源数据修改。选中后立即读回真实原字节，只允许当前位置与预检的中央目录、EOCD、ZIP64 record/locator 起点跳转，读取不能进入目录前的数据。选中目录内部错误继续报错，不能换用旧目录“成功”。只有库成功构建后才解锁真实 local/header/压缩数据读取，随后核对库条目与预检条目并验证 local 头/字节区间。

适配器依赖锁定库的 Read/Seek 公开接口；若将来库改变解析访问方式，只能在新增定向测试后升级，不能遇到拒绝就自动退回普通 File 读取。

## 最小回归证据

2026-10-24，GNU Rust 1.94.0 + MinGW-w64，独立 `tempfile` 目录：已有 9 例在专用读取器接入后全部通过，新增 EOCD 回退定向例通过（共 10 例覆盖）。MSVC 环境未安装，未声明 MSVC 验收。

```powershell
$env:PATH = 'C:\mingw64\bin;' + $env:PATH
$env:CARGO_TARGET_DIR = 'C:\codex_tmp\math-bank-rust-gnu'
cargo +1.94.0-x86_64-pc-windows-gnu test -p math-bank-core --test archive --offline --locked
cargo +1.94.0-x86_64-pc-windows-gnu test -p math-bank-core --test archive only_the_preflighted_footer --offline --locked
```

覆盖 `crates/core/tests/archive.rs`：

- Stored/Deflated 中文空格路径、空文件/空 ZIP、实际计数恰好达到限制；ZIP64 结束记录和 local 大文件标志。
- 真正篡改 local+central 未压缩尺寸并保留完整 256 KiB 压缩流，伪造前 16 字节 CRC，实际 32 字节上限在第 33 字节拒绝；另验证实际尺寸不一致。
- 原始重复条目（库会合并）、大小写、文件/目录冲突、非法 Windows 路径、加密、多卷、symlink/特殊类型及可调元数据限额。
- 仅 256 字节 ZIP64 扩展区配合 64 字节测试上限，拒绝发生于库扩展区分配之前，不使用大内存探针。
- 前置 2 条 ZIP + 尾部 1 条带坏 AES extra 的 ZIP：裸锁定库回退返回旧 2 条；专用读取器拒绝且不建立暂存。5000 字节注释内伪 EOCD：裸库选择旧 2 条；专用读取器仅解出预检的 `current` 文件。
- CRC 失败和写出部分文件后取消清理本次目录；既有目标/无关标记保留；输入字节不变；Windows 输入写入/重命名阻止；真实 Windows junction 拒绝。

未执行正式题库扫描/解压，未新增正式导入入口。尚须实现 manifest/版本/摘要、HTML 执行内容拒绝、素材/原稿校验、引用关系、SQLite 备份暂存校验与可恢复切换后，才可能进入完整课程/备份验收。

## 独立审查补充

2026-10-24，另一审查任务只读追踪锁定库 `MagicFinder::next`、`find_central_directory` 和 `get_metadata`：每个魔数命中在字段解析前必须经过 `SeekFrom::Start(magic_pos)`。专用读取器先拒绝非预检候选的该跳转，因而封闭点位于旧候选中央目录 `Vec::with_capacity` 之前。对 Read/Seek 的 checked arithmetic、精确 EOF 和 ZIP64 locator 分支未发现当前 Windows x64 文件范围内的溢出缺口。

额外用独立目录执行 5 个小探针，而非重复全量测试：最大 65535 字节注释、data descriptor、阶段0旧 Python 课程 ZIP、阶段0旧 v1 备份 ZIP 均通过且输出与 Python ZIP 读取逐字节相等；较早 EOCD 声称 60000 项、当前 1 项坏 AES extra 的 70260 字节样本，在 `maximum_entries=1` 下于非白名单 footer 跳转拒绝，未建立暂存。该拒绝样本在提取调用中的最大单次 Rust allocator 请求为 65557 字节；**这不是进程峰值、native 分配或一般内存上限**。

证据与可复现小工具保留于 `qa/rust-migration/prototype-20261024/archive-independent-review/README.md`、`results.json`、`probe.rs` 和 `fixtures.py`；未复制依赖或 build。未访问正式 data。MSVC、真实大 ZIP 峰值、完整 fuzzing、未来库版本及完整导入/恢复语义仍未验证，不能把容器层审查写成正式迁移验收完成。
