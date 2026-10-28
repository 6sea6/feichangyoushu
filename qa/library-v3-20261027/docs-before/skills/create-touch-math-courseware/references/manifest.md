# 内容清单与命令

图形可选字段 `layout_revision` 用于有意修正旧版初始布局。仅在需要覆盖该原图旧位置/缩放时更换版本值；加载时只复位版本不一致的原图，不清除题目笔迹。整组选项应使用同一版本；普通改图或追加章节不要无故改变此字段。

## 环境

生成端使用 Python（Pillow）及已安装教案技能的共享数学排版模块（默认同级发现，可用 `--provider` 指定），PDF 提取另需 PyMuPDF；浏览器检查使用 Node.js + Playwright。先定位当前环境的已安装依赖或工作区依赖工具，不复制本机运行时的绝对路径到技能。生成的 HTML 不需要这些软件，文件和媒体全部内嵌。

## 分类合并已有课件

用户要求按课件分类时可增加一个分类首页，原二/三/四级分别成为三/四/五级；同一文件可混合深度。未分组的生成规则不变，已分组的 HTML 不再叠加分类层级。

合并清单的 `id` 是新课件的稳定 ID；`groups` 顺序决定分类顺序，每组含 ASCII `id`、显示 `title` 与相对清单或绝对 `html` 路径，至少两组。兼容已有普通 HTML 与分块 HTML；合并后统一采用技能的分块运行时。既有 `runtime_from` 字段继续指定基础模板来源（页面外壳、工具栏和基础样式），省略时采用首组；固定题干图片、旧资源键和布局修订由共享恢复逻辑保留，不因来源封装不同增加选择步骤。

```json
{"id":"math-practice-merged","title":"初二数学触控课件","runtime_from":"lesson-practice","groups":[
  {"id":"weekend-homework","title":"周末作业","html":"周末作业.html"},
  {"id":"lesson-practice","title":"课时练习","html":"课时练习.html"}
]}
```

```text
python <skill>/scripts/merge.py --manifest work/merged-course.json --output outputs/合并课件.html
```

合并器读取本技能已有自包含 HTML 的元数据、页面和状态，保留题目、续页、图形、课时与章节 ID；源文件不改写。重复的自动目录页 ID 会按分类 ID 确定性区分并同步链接；题目或图形等稳定内容 ID 冲突时报错，不静默覆盖。各分类保留原字号、题图和布局，分类目录更名并增加返回分类首页按钮；题目顺序不跨分类串接。已保存的内嵌状态合并到新课件，浏览器中未写入源 HTML 的记录不包含在输入文件中。

运行时元数据保留 `pages` 和 `counts`，增加 `groups` 与页面的 `group`；每组记录原课件 ID、来源摘要、入口、`navigation` 和 `navigationLevels`，旧文件缺省 `auto`。顶层深度为最大值，首页类别为 `classification`。分类目录沿用十五项容量与分页规则；保存合并清单及稳定 ID 用于维护。

只合并已认可 HTML 时沿用题图，不重复执行图片增强审批。按三尺寸检查合并前后布局与逐页内容一致；对原课件继承的问题记录来源，对新增加的分类目录完整验收。板书、图片手势、导出与重新打开也要覆盖各分类。

## 最小内容清单

清单保留真实 `chapters`、`lessons` 和 `sections`。顶层 `navigation` 可为 `auto`（缺省）、`flat` 或 `hierarchical`：`auto` 沿用来源数量规则，单份文件为“题目目录 → 题目/续页”二级，多文件单章节三级、多章节四级；`flat` 始终二级，`hierarchical` 按真实单/多章节为三级/四级。扁平目录按容量分页，章节和课时保留为栏目上下文。首页没有不存在的上级。

来源数量从全部题目的 `sources[].file` 计算，也可用顶层 `source_files` 补充完整内容文件列表（字符串数组）。同一文件统一使用相对清单路径或绝对路径，路径会规范化去重；不将 PDF 提取页、裁剪图片、风格参考 HTML、生成资产当作新内容来源。纯文字输入可保存为一份 UTF-8 来源文件。单份多页 PDF 仍是一份文件。

章节/课时目录默认每页十五项，三列紧凑按钮，最多五行，不足时只生成实际行数；超过容量才分页。按钮只显示序号和完整名称。目录不显示题数、栏目数、总数和数字页码，单页没有分页控件，多页保留上一页/下一页按钮；题目页保留题目及续页进度。内部统计及清单字段不受显示精简影响。

```json
{
  "id": "math-course-a",
  "title": "数学课堂",
  "chapters": [{
    "id": "ch-congruence", "title": "三角形全等",
    "lessons": [{
      "id": "lesson-hl", "title": "直角三角形全等的判定",
      "sections": [{
        "id": "hl-practice", "title": "反馈训练",
        "questions": [{
          "id": "hl-practice-q1", "number": "1", "label": "反馈1",
          "sources": [{"file": "讲义.pdf", "page": 2}],
          "pages": [{
            "id": "hl-practice-q1-main",
            "html": "<p>如图，已知 <i>AB</i>＝<i>AC</i>，求证……</p>",
            "layout": "right",
            "figures": [{"id": "hl-practice-q1-fig", "src": "assets/figure.svg", "alt": "题1三角形示意图"}]
          }]
        }]
      }]
    }]
  }]
}
```

- 所有内容对象使用全清单唯一的 ASCII `id`，仅含字母、数字、点、横线、下划线；添加章节、重排已有题目时保留已有 ID 和课件 ID。更换为另一套课件时更换课件 ID，避免笔迹串用。生成的 `root-N` 和 `*-catalog-N` 为目录保留名称。
- 课时有明确节次和课时顺序时统一采用“17.1.1 提公因式法”等标题，同一节后续为17.1.2；保留主题名称。只有来源明确时才编号，复习或活动课不臆造节次。修改 `lessons[].title` 同步目录及题目页，保留内部ID。
- 题号和按钮文字与内部 ID 独立；不同栏目可以同为“第1题”。`label` 缺省使用 `number`。目录按清单顺序，不重新排序。
- 每题 `sources` 必填，可列多份材料；图片来源页码填 1，多页图像按帧计数。`pages` 是人工按语义拆分的续页，数量无硬编码上限。每个续页也必须有稳定 ID。
- `html` 用普通 HTML 表达题干、段落、小问和选项；数学优先 MathML，分数也可用 `.fraction` 的上下两层 `span`。保留上标、下标、角、三角形、单位与空格，不能用字符串直接拼接 PDF 碎片代替核对。页面正文不接受脚本、图片、事件或外部资源。
- 字体与标记统一见[共享数学排版](../../create-math-lesson-plan/references/math-typography.md)。生成器支持旧 `<i>`、`.unit` 和显式 `data-math-role`，并规范 MathML 的实际字体选择。不要在 MathML 中放 HTML `<i>`；保留普通字符、空格、分数和上下标结构。
- `layout` 为 `text`、`right`、`bottom`、`options`。右图或底图每页一幅；图形选项每页最多四幅，`label` 填 A/B/C/D。更多选项拆续页，每页保留题干和原字母。默认选项图上移至题干下方，字母统一居中。文字选项默认使用下述两列结构；长式使用 `cols1`，仅明确适合四列时使用既有 `cols4`。
- `figures[].src` 相对清单文件解析，支持 PNG/JPG/WebP/SVG。`alt` 必填；图片不从远程 URL 下载。最终封装中栅格图统一使用无损 WebP，SVG 保留矢量；输出不依赖素材路径。
- `figures[].id` 是全清单唯一的页面图形实例 ID；可选 `asset_id` 是素材审批 ID，可被多个实例复用，缺省等于 `id`。同一素材各实例使用相同图片、不同实例 ID，位置/缩放分别保存。输出对应 `data-figure-id` 和 `data-asset-id`；不要把审批 ID 当作实例 ID。
- 数据包制作按[AI 逐页排版验收](../../create-math-data-package/references/workflow.md#制作端排版复核)实际查看全部目录、题目和续页。pages 保存确认的语义分页，layout、placement 保存必要版式与位置；不强制所有页面写固定坐标，也不为减少体积限制必要布局。保持题目、页面和图形实例 ID，只更新涉及实例的 layout_revision，保留其他图形及笔迹记录。
- `figures[].placement` 可指定设计坐标 `x`、`y`、`width`（1600×900），在默认排版需要微调时保存 AI 确认的位置和等比尺寸。数据包路线的图高是项目规则中的初始参考，允许 AI 根据实际图文空间与可读性微调；更新涉及实例的 layout_revision，保留底部工具和导航安全区。每幅图单独核对，不用本次案例的坐标批量套图。
- `compact: true` 保留30px紧凑模式；正常为35px，选项与小题继承正文大小。仅35px排版确实拥挤时使用，页面可选字段 `compact_reason` 记录原因（新制作或修改的紧凑页应填写，旧清单兼容，缺失原因列待核验）。不再缩小到无法课堂阅读；超过安全区则按完整小问或证明步骤拆页。自动边界检查会指出需要拆分的页。
- SVG 应自包含，声明 viewBox，文字标签有留白；禁止脚本、foreignObject、外链。图形的数学关系由制作时核对，移动/缩放不会改变内部结构。

## 文字选项与编号小题

无需改变原有 `html` 字段。将标签与公式分开为两个span，用 `options`（选项）或 `subitems`（计算小题）容器：

```html
<div class="options">
  <div class="math-item"><span class="item-label">A.</span><span class="item-body"><i>x</i><sup>2</sup>＋1</span></div>
  <div class="math-item"><span class="item-label">B.</span><span class="item-body"><i>x</i>＋1</span></div>
</div>
<div class="subitems cols1">
  <div class="math-item"><span class="item-label">(1)</span><span class="item-body">长算式或完整小问</span></div>
</div>
```

默认两列；测量每个完整公式在可用列宽下的边界，放不下则作者改用 `cols1` 并重新检查，不拆散标签和公式、不缩小字号。标签槽默认选项1.6em、小题约2.06em；多位编号可整组增大槽宽。原有未分标签的HTML仍可构建，但审查会要求人工核对对齐。图形选项继续用 `layout: options`，不套用文字选项的行距。

## 工作命令

### 默认封装

`build.py` 与 `merge.py` 共用 `scripts/course_package.py`，按内容去重素材；栅格用 Pillow `lossless=True, exact=True` 编码并比较解码后的 RGBA 像素，保留透明度、尺寸和 ICC 信息。已有无损 WebP 可直接复用；SVG 不栅格化。转码不恢复 JPEG 等源图已经损失的细节，也不改写来源、批准候选或审批记录。转换结果即使略大也不改用有损编码。

单文件内包含 `course-data`、`portable-state`、`pack-data`、`packed-pages` 和 `packed-assets`；页面图片用 `data-pack-asset` 指向共享资源。只预创建首页，其余页面访问时创建；正常运行最多保留三页并释放不再使用的图片 URL 和窗口监听器。浏览器仍会读取整份 HTML，不能把此结构称为按需读盘或承诺扩充后启动时间不变。

`courseware.goTo`、元数据与存储键保持原有接口；`courseware.materializeAll()` 仅供全页审查展开，`courseware.packed` 提供已解析状态、已创建页数及图片 URL 数量。维护已有 HTML 时使用共享读取与写入函数，避免只扫描当前 DOM 而漏掉未展开的页面。保存包含全部页面和素材，图形状态引用素材键，不写入临时 Blob URL。

下列命令中的技能目录、Python 和 Node 由当前环境解析，不使用固定用户名、盘符或项目路径。

```text
python <skill>/scripts/extract_sources.py 教材.pdf 截图.png --output work/extracted
python <skill>/scripts/build.py --manifest work/course.json --output output/数学触控课件.html
node <skill>/scripts/audit.cjs --html output/数学触控课件.html --output work/qa --module-root <node_modules> --channel msedge --screenshots
```

`extract_sources.py` 提供全文、整页截图和未裁剪内嵌图，不自动认定章节或完成 OCR。排版前先看 `sources.json` 和全部整页来源，清点题目、条件、选项和图；`needs_visual_ocr` 仅辅助定位，未标记页也必须看图核对。纯文字可直接编入清单。暂不支持 DOCX/PPTX 自动提取。

`audit.cjs` 默认检查全部页面和三种桌面尺寸；`--screenshots` 在 1366×768 保存每页截图。可传 `--browser <executable>` 或 `--cdp http://127.0.0.1:PORT` 检查独立浏览器实例。没有相应浏览器时明确实际使用的浏览器，不能把 Chromium 结果称作 360 实测。
用户明确完成图片验收后加 `--images-approved`，继续布局及实际44px触控检查，不再产生图片比对待办；该参数本身不表示用户批准。

模板回归样例与脚本（样例的第一题带图，避免把仅文字的真实首题用于手势测试）：

```text
python <skill>/scripts/make_fixtures.py --output work/fixtures
python <skill>/scripts/build.py --manifest work/fixtures/single.json --output work/fixtures/single.html
python <skill>/scripts/build.py --manifest work/fixtures/appended.json --output work/fixtures/appended.html
node <skill>/scripts/regression.cjs --html work/fixtures/single.html --appended work/fixtures/appended.html --output work/touch-qa --module-root <node_modules> --channel msedge
node <skill>/scripts/packed-regression.cjs --html work/fixtures/multi.html --output work/packed-qa --module-root <node_modules> --channel msedge
```

同样生成 one-file.json、one-file-paged.json、compact-13.json、compact-15.json、single-paged.json、multi.json、chapter-paged.json 和 large.json 对应的 HTML，并运行 `audit.cjs` 检查分页规模与二级/三级/四级导航；one-file 覆盖一份文件包含多章节的扁平目录，one-file-paged 覆盖二级目录分页，compact-13/compact-15 覆盖含长标题的十三/十五课时同屏，single-paged 覆盖十六课时分页，chapter-paged 覆盖十六章节分页。分类合并另用内容 ID 不同的二/三/四级样例合并，检查三/四/五级混合返回链、目录 ID 冲突处理、分类分页与内嵌状态保留；`regression.cjs --group <分类ID>` 可选择分类运行交互回归。所有测试输出放项目工作目录，不写入技能资产。

另生成 one-file-appended.json 对应的 HTML，并用 `regression.cjs --html one-file.html --appended one-file-appended.html` 检查二级导航在追加第二份来源后切换为四级时，旧题目笔迹仍然保留。该用例使用相同课件 ID 和已有题目 ID。

## 扩充课件

保存清单作为后续维护来源，在 `chapters` 中追加章节。保留所有旧内容 ID，再生成同一课件：题目笔迹键使用课件 ID 和续页 ID，与页码和目录分页无关。目录位置改变时自动更新返回链接。不要只给出最终 HTML 后丢弃维护清单；将清单留在课件项目内，不必默认作为用户下载项。

追加实际内容后，`auto` 重新按来源与章节数统计层级，显式 `flat/hierarchical` 保持其选择。若仅合并、拆包或重命名来源文件而未改变教学组织，维护时以 `flat/hierarchical` 保留原结构，不能因文件数量变化擅自改目录。题目/续页 ID 不变，返回目标重新计算。

稳定 ID 保留旧笔迹的存储键，但正文换行、字号、图位置或续页内容重排后，旧笔迹不会自动跟随内容。保留原布局可避免错位；必须重排时先保留已保存版本，检查受影响页并说明旧笔迹需要重新对齐。图形状态按实例 ID 恢复变换和副本，新增原图保留、删除原图不复活；旧副本素材已不存在时跳过并提示。

浏览器本地记录优先于导出文件内的同课件记录；导出包含全部笔迹、图形位置和副本。不同电脑首次打开导出文件恢复内嵌记录。删除浏览器本地数据前先导出。

导航选择不改变真实课时；支持任意章节与课时数量。题号目录每页最多五栏、每栏不超过十题；扁平目录默认每栏八题，为较长来源上下文和44px实际触控目标留出空间。目录顺序沿用来源。默认正文35px，密集页30px；三尺寸及触控验收见质量参考。

## 字体回归

更改数学排版或生成器后，生成 `make_fixtures.py` 的 `typography.json` 并构建 HTML，再执行：

```text
node <skill>/scripts/typography-regression.cjs --html work/fixtures/typography.html --output work/font-qa --module-root <node_modules> --channel msedge
```

该检查使用浏览器实际 glyph provider 核对变量、数字、上下标、单位、缩写和选项，输出字体证据与截图。字体检查不替代全部题目的内容和布局验收。
