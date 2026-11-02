from pathlib import Path
R=Path(__file__).resolve().parents[2]
changes={
 R/'打印图片规则.md':[
 ('选择、填空题的共用图片行按可用行宽均分逻辑图格','选择、填空题的共用图片行优先按逻辑图格比例分配行宽'),
 ('组合图占两格）。整张图片','组合图占两格）。每幅图片实际打印宽度是区域宽度的下限：按比例分配不足时，先固定该图的最小区域，再将剩余空间按其他图的逻辑格数分配，直到全部满足；只有图片实际宽度之和加间隔超过行宽时才因宽度换行。不能因为均分后的某一格偏窄，就放弃总宽度足够的共排候选。整张图片'),
 ('原尺寸无法放进均分区域时按原顺序换行','原尺寸总宽度加间隔超过行宽时按原顺序换行')],
 R/'数据包协议.md':[
 ('短题共用图行继续均分逻辑图格','短题共用图行优先按逻辑格数分配区域，以图片实际打印宽度为下限，必要时重新分配区域余量；总宽度加间隔超限才因宽度换行，不缩放图片')],
 Path('C:/Users/MSI-NB/.codex/skills/create-math-data-package/references/workflow.md'):[
 ('短题共用图行按逻辑图格均分行宽，已标注组合图按子图列数占格','短题共用图行优先按逻辑格数分配行宽，已标注组合图按子图列数占格；实际打印宽度优先于分格比例，区域不足时从其他图格的余量重新分配，总宽度加间隔超限才换行，不缩图凑列')]
}
for path,replacements in changes.items():
 s=path.read_text('utf-8')
 for old,new in replacements:
  assert s.count(old)==1,(path,old,s.count(old));s=s.replace(old,new)
 path.write_text(s,'utf-8')
