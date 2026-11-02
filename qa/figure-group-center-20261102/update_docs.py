from pathlib import Path
R=Path(__file__).resolve().parents[2]
replacements={
 R/'打印图片规则.md':('不能因为均分后的某一格偏窄，就放弃总宽度足够的共排候选。','不能因为均分后的某一格偏窄，就放弃总宽度足够的共排候选。满足宽度下限后，均衡首尾区域超出图片宽度的余量，使整组图片画布边界相对当前行左右留白相等；每图及其图注仍在各自区域内居中。逻辑格数是优先比例，不得以严格维持比例为由让整组偏向一侧。此处按素材画布边界计算，不猜测图内轮廓或裁改批准素材。'),
 R/'数据包协议.md':('必要时重新分配区域余量；总宽度加间隔超限才因宽度换行，不缩放图片','必要时重新分配区域余量，再均衡首尾区域的多余宽度，使整组左右留白相等；总宽度加间隔超限才因宽度换行，不缩放图片'),
 Path('C:/Users/MSI-NB/.codex/skills/create-math-data-package/references/workflow.md'):('总宽度加间隔超限才换行，不缩图凑列','总宽度加间隔超限才换行，不缩图凑列；首尾格多余宽度均衡，使整组图片左右留白相等，不能只检查格内居中而忽略整组偏移')
}
for p,(old,new)in replacements.items():
 s=p.read_text('utf-8');assert s.count(old)==1;(p).write_text(s.replace(old,new),'utf-8')
