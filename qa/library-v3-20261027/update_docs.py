from pathlib import Path
import shutil

ROOT=Path(__file__).resolve().parents[2]
SKILLS=Path('C:/Users/MSI-NB/.codex/skills')
BACKUP=Path(__file__).resolve().parent/'docs-before'

def edit(path, transform):
    text=path.read_text(encoding='utf-8-sig')
    relative=path.relative_to(ROOT) if path.is_relative_to(ROOT) else Path('skills')/path.relative_to(SKILLS)
    backup=BACKUP/relative
    if not backup.exists():
        backup.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(path,backup)
    changed=transform(text)
    assert changed!=text, str(path)
    path.write_text(changed,encoding='utf-8')

def contract(s):
    s=s.replace('旧包的单题 title 导入时丢弃。','新版包出现单题 title 会拒绝。')
    s=s.replace('构建为 v2','构建为 v3').replace('单个v2课程包','单个v3课程包')
    start=s.index('- 程序“资料导入”页可直接导出')
    end=s.index('- `pages[].html`',start)
    s=s[:start]+'''- 程序“资料导入”页与 `course export-library --data-dir <绝对题库目录> --output <绝对整库.zip>` 导出同一 v3 格式。每题必须显式保存稳定 `source_key`；新制作缺省由构建器生成 `course:<制作课程ID>:<题目ID>`，续版与整库合并保留原值，不因换包名、移动目录或重命名包内 ID 改变。禁止根据数字题号或正文相似度推断身份。
- 普通导入只接受 v3，v2 及更早包须重新制作，不走兼容别名。当前内容统一保存于 `pages`，不再写 `current_content`、平行题干或旧打印正文。单题 `classroom_layout` 仍可保存参考参数；题篮、错题、笔记、任务、快照和个人设置属于备份，不属于资料包。
'''+s[end:]
    s=s.replace('旧显式 html/尺寸仍可读，新制作不复制正文、不逐题写默认值。','不写平行打印 html，不逐题抄默认尺寸。')
    s=s.replace('本地数字题号。默认保留本地编辑；','本地数字题号。默认保留本地编辑；')
    s+='''
## v3 内容、复验与一次性迁移

新制作优先使用既有 `text/right/bottom/options` 语义布局，由 AI 查看全部页面后将必要微调存为 placement/layout_revision；可用 `layout:"authored"`、`classes` 和安全的内联样式保存确认的完整课堂正文布局。authored 页面中的 img 只引用已声明的批准素材，figures 保留同一实例 ID 和打印提示；不把题头、导航、工具或脚本写入正文。普通页不必写固定坐标。320px 是初始参考，允许 AI 按实际空间和可读性等比微调。

`course import <v3.zip> --data-dir <独立目录> --preview-only` 只检查和对比，不应用导入；相同包应全部 unchanged。制作一题修订时用更高 revision，在已导入原包的独立库确认只有该题 updated，其他题 unchanged；本地同字段有改动时仍应 conflict 且默认保留。导入器为所有题保存统一 package_baseline，不能把格式外壳差异当作正文修订。

仅当用户明确授权升级现有题库时，先以当前库为内容依据、独立副本验收并检查所有稳定身份，再用 `course migrate <完整v3.zip> --data-dir <目标目录>`。该命令拒绝无法对应的新题，先完整备份，再采用已确认的新正文与布局建立基线，保持本地数字 ID、个人笔记、题篮、错题及审核标志。它会采用迁移包的内容，不能用于未经确认的普通更新。日常制作不据此自动改正式题库。
'''
    return s
edit(SKILLS/'create-math-data-package/references/project-contract.md',contract)
edit(SKILLS/'create-math-data-package/SKILL.md',lambda s:s.replace('保留真实目录、稳定 ID、课堂续页','发布 v3 并为每题保留显式稳定 source_key，后续修订及整库合并不改身份；不生成旧版包或 current_content 平行正文。保留真实目录、稳定 ID、课堂续页'))
edit(SKILLS/'create-math-data-package/references/preflight.md',lambda s:s.replace('先确认目标 EXE 的 `course --help`','先确认目标 EXE 的 `course --help`、v3 构建与显式稳定 source_key；确认旧版包被拒绝，同一 v3 包重复导入为 unchanged，再'))
edit(SKILLS/'create-math-data-package/references/workflow.md',lambda s:s.replace('相同包重复导入不得复制整套题，','发布格式和稳定 source_key 遵守[项目接口](project-contract.md#v3-内容复验与一次性迁移)，只制作 v3；正文与已确认布局统一保存在 pages，不维护 current_content。相同包重复预览须全部 unchanged，不得复制整套题；单题修订须验证只更新该题，'))
edit(SKILLS/'create-touch-math-courseware/references/manifest.md',lambda s:s.replace('- 数据包制作按[AI 逐页排版验收]', '- 数据包制作发布 v3；每题显式保留稳定 source_key，新制作可由 Rust 构建器生成，修订/合并必须沿用，不能因更换包内 ID 改变身份。pages 是正文与确认布局的唯一来源，不写 current_content；完整协议见[项目接口](../../create-math-data-package/references/project-contract.md)。需要保存完整已确认几何时可用 authored 页面，普通页继续用 text/right/bottom/options 和必要 placement。\n- 数据包制作按[AI 逐页排版验收]'))
edit(SKILLS/'create-touch-math-courseware/references/quality.md',lambda s:s+'\n数据包路线只发布 v3，检查每题稳定 source_key、pages 唯一正文和确认布局。独立导入后的相同包应全部 unchanged；单题修订仅该题 updated，本地冲突默认保留。完整正文布局 authored 中的图实例在课堂与打印各出现一次，保存重开、导入再导出后几何与复位基准一致。\n')

def protocol(s):
    a=s.index('合并课程包必须保留')
    b=s.index('选择 ZIP 后',a)
    s=s[:a]+'''v3 每道题必须显式保存稳定 `source_key`。合并课程、改包名或重命名包内 id 不改变此值；导入按它精确匹配，不使用旧包别名、数字题号或正文相似度。正常入口拒绝 v2 及更早数据包；既有库升级使用经授权、已备份的一次性迁移流程。

'''+s[b:]
    a=s.index('整库导出使用稳定课程身份')
    b=s.index('上传预览响应',a)
    s=s[:a]+'''整库导出使用稳定课程身份 `math-bank-library`，每题必填 `source_key` 保留其来源身份。包内目录、续页和题图实例重命名防冲突，原题号、逻辑目录、来源及分页保留。当前正文与确认布局统一写 `pages`；不接受 `current_content`、单题 `title` 或平行打印正文。单题可选 `classroom_layout` 保存参考参数。源库的个人笔记、审核标志、题篮和错题由迁移/备份保留，不作为课程内容分发。

'''+s[b:]
    s=s.replace('v2 ZIP','v3 ZIP').replace('## 分发协议 v2','## 分发协议 v3').replace('整数 `2`','整数 `3`').replace('当前只接受 v2 课程包','当前只接受 v3 课程包')
    s=s.replace('旧包显式保存的公共360/400高度沿用当前320默认（仅在导出副本归一），不改正式记录；其他人工尺寸保留。','320px 是可微调的参考图高；v3 显式保存的其他高度和人工尺寸原样尊重。仅一次性迁移旧记录时按旧运行时规则归一360/400默认。')
    s=s.replace('稳定 `id`、原题号 `number` 和有序 `pages`','稳定 `id`、必填稳定 `source_key`、原题号 `number` 和有序 `pages`')
    s=s.replace('布局为 `text/right/bottom/options`','布局为 `text/right/bottom/options/authored`')
    s=s.replace('紧凑页须说明原因；课堂续页','authored 可附 `classes:string[]`，html 保存已确认正文与图形几何，允许安全样式及已声明的受管图片，禁脚本/事件/外部资源；figures 是同一图片实例的素材与打印声明，不能再叠加生成一遍。其他布局由 html 正文和 figures 共同组成。紧凑页须说明原因；课堂续页')
    s=s.replace('完整校验以 [backend/course_package.py](backend/course_package.py) 为准，制作与导入共用此实现。','完整校验以 crates/core/src/course_package.rs、course_validation.rs 及原生图像/PDF 校验器为准，制作与导入共用此实现。旧 Python 命令只转发 Rust。')
    s=s.replace('当前source_key可选身份也参与清单摘要。没有数据库格式迁移，不新增ZIP格式。','稳定 source_key 与 pages 一起参与摘要。v3 导入记录统一 package_baseline；格式版本与课程 revision 独立。')
    a=s.index('```powershell',s.index('## 制作与更新'))
    b=s.index('```',a+3)+3
    s=s[:a]+'''```powershell
$courseApp = 'D:\\实验\\1\\dev-runtime\\feichang-math.exe'
& $courseApp course build --manifest 'D:\\制作\\manifest.json' --assets 'D:\\制作\\assets.json' --output 'D:\\交付\\课程.zip' --revision 1
& $courseApp course validate 'D:\\交付\\课程.zip'
& $courseApp course import 'D:\\交付\\课程.zip' --data-dir 'D:\\验收\\独立题库'
& $courseApp course import 'D:\\交付\\课程.zip' --data-dir 'D:\\验收\\独立题库' --preview-only
& $courseApp course preview 'D:\\交付\\课程.zip' --output 'D:\\验收\\预览' --formats html docx pdf
```
'''+s[b:]
    s+='''
## 既有库一次性升级

`course export-library --data-dir <绝对目录> --output <绝对ZIP>` 与界面使用同一渲染/封装服务，捕获当前确认的内容与布局生成 v3。`course migrate <完整v3.zip> --data-dir <目标目录>` 只在用户明确授权后使用：独立副本先验证，所有题必须对应已有 source_key；应用前创建完整备份，保留数字 ID、笔记、题篮、错题及审核标志，采用包中已确认内容建立基线。它会采用迁移包内容，不能代替普通冲突预览。迁移后相同包全部 unchanged，单题更高 revision 仅该题 updated。缺席题不删除。
'''
    return s
edit(ROOT/'数据包协议.md',protocol)
edit(ROOT/'README.md',lambda s:s.replace('v2 数据包','v3 数据包').replace('v2 ZIP','v3 ZIP').replace('只接受 v2 包','只接受 v3 包').replace('不兼容旧版课程包','不兼容 v2 及更早课程包'))
edit(ROOT/'migration/课程制作CLI.md',lambda s:s+'\n## v3 稳定身份与整库升级\n\n构建只发布 v3；所有题保存显式 source_key，pages 是当前正文与确认布局的唯一来源。旧版 ZIP 导入直接拒绝。`course import <ZIP> --data-dir <独立目录> --preview-only` 只生成对比报告，不应用导入。`course export-library --data-dir <目录> --output <ZIP>` 导出全库。用户明确授权并完成独立验收后，`course migrate <完整v3.zip> --data-dir <目录>` 备份并建立新基线，拒绝不能对应的题，保持个人数据与数字 ID；会采用迁移包的确认内容。详细字段见根目录数据包协议。\n')
print('updated skill references and project contract')
