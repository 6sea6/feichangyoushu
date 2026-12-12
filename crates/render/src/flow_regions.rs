//! Page-bounded local wrapping. Source questions stay independent.
use crate::{
    Block, ExportDocument, Inline, QuestionKind, ShortQuestionFlow, Table, TableCell, TableRole,
};
use math_bank_core::{
    export_tree,
    print_rules::{PT_MM, PrintMetrics},
};
#[cfg(test)]
const WIDTH: f64 = 175.;
const INK_GUARD: f64 = 1.5;
const QUESTION_GAP: f64 = 8. * PT_MM;
const PARAGRAPH_GAP: f64 = 2.;
fn cell(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}
fn side(body: &[Block]) -> Option<&Table> {
    let (last,head)=body.split_last()?;
    if !head.iter().all(|b|matches!(b,Block::Paragraph{..}|Block::Formula{..})){return None;}
    match last {
        Block::Table { value }
            if value.role == TableRole::Layout
                && value.columns_mm.len() == 3
                && value.rows.len() == 1
                && value.rows[0].len() == 3
                && value.rows[0][1].content.is_empty()
                && value.rows[0]
                    .iter()
                    .all(|c| c.row_span == 1 && c.column_span == 1) =>
        {
            Some(value)
        }
        _ => None,
    }
}
fn pictures(body: &[Block]) -> usize {
    body.iter()
        .map(|b| match b {
            Block::Figure { .. } => 1,
            Block::Table { value } => value
                .rows
                .iter()
                .flatten()
                .map(|c| pictures(&c.content))
                .sum(),
            Block::FlowBox { content, .. } => pictures(content),
            _ => 0,
        })
        .sum()
}
pub(crate) fn picture_height(body: &[Block]) -> Option<f64> {
    body.iter().find_map(|b| match b {
        Block::Figure { value } => Some(value.height_mm),
        Block::Table { value } => value
            .rows
            .iter()
            .flatten()
            .find_map(|c| picture_height(&c.content)),
        _ => None,
    })
}
pub(crate) fn heading(content: &[Inline]) -> bool {
    let text = content
        .iter()
        .filter_map(|i| match i {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    text.trim_start()
        .chars()
        .next()
        .is_some_and(|c| "一二三四五六七八九十".contains(c))
        && text.contains(['、', '.', '．'])
        && ["选择题", "填空题", "解答题", "综合题"]
            .iter()
            .any(|s| text.contains(s))
}
#[derive(Clone)]
struct Atom {
    inline: Inline,
    width: f64,
    height: f64,
}
#[derive(Clone)]
enum PieceKind {
    Text(Vec<Atom>),
    Options(Table),
}
#[derive(Clone)]
struct Piece {
    question: usize,
    key: usize,
    gap: f64,
    kind: PieceKind,
}
#[derive(Clone)]
struct Row {
    question: usize,
    key: usize,
    start: usize,
    end: usize,
    top: f64,
    height: f64,
    gap: f64,
    side: bool,
    hard_break: bool,
    content: Vec<Block>,
}
/// Measurements choose the band, never force every estimated text line to be a
/// separate paragraph. Readers retain their own natural line breaking inside it.
fn fragments(rows: &[Row]) -> Vec<Row> {
    let mut result = Vec::<Row>::new();
    for row in rows {
        if let Some(previous) = result.last_mut() {
            if previous.question == row.question
                && previous.key == row.key
                && previous.end == row.start
                && previous.side == row.side
                && !previous.hard_break
                && row.gap == 0.
            {
                if let (
                    [Block::Paragraph { content: before }],
                    [Block::Paragraph { content: after }],
                ) = (previous.content.as_mut_slice(), row.content.as_slice())
                {
                    before.extend(after.clone());
                    previous.end = row.end;
                    previous.height += row.height;
                    previous.hard_break = row.hard_break;
                    continue;
                }
            }
        }
        result.push(row.clone());
    }
    result
}
impl Row {
    fn bottom(&self) -> f64 {
        self.top + self.gap + self.height
    }
    fn block(&self) -> Block {
        Block::FlowBox {
            content: self.content.clone(),
            height_mm: self.height,
            gap_before_mm: self.gap,
        }
    }
    fn signature(&self) -> (usize, usize, usize) {
        (self.key, self.start, self.end)
    }
}
fn text_atom(source: &Inline, text: String) -> Inline {
    match source {
        Inline::StyledText { formatting, .. } => Inline::StyledText {
            text,
            formatting: *formatting,
        },
        Inline::Text { style, .. } => Inline::Text {
            text,
            style: *style,
        },
        _ => unreachable!(),
    }
}
fn base_line_mm(metrics: &(impl PrintMetrics + ?Sized)) -> Option<f64> {
    Some(
        metrics
            .text_height_with_baseline_pt("国Ag", 10.5)?
            .max(10.5)
            * 1.2
            * PT_MM,
    )
}
fn atom_with_base(
    inline: Inline,
    base: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Atom> {
    let (width, height) = match &inline {
        Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
            let size = if let Inline::StyledText { formatting, .. } = &inline {
                formatting.size_pt.unwrap_or(10.5)
            } else {
                10.5
            };
            (
                metrics.text_width_pt(text, size)? * PT_MM,
                metrics.text_height_with_baseline_pt(text, size)?.max(size) * 1.2 * PT_MM,
            )
        }
        Inline::Blank { width_mm } => (*width_mm, base),
        Inline::AnswerSlot{width_mm,fence_width_mm,..}=>(width_mm+fence_width_mm,base),
        Inline::Formula { value } => {
            let (w, h) = metrics.math_ast_size_pt(
                value.ast_hash64(),
                &mut || {
                    let tree = export_tree::parse(&value.to_mathml().ok()?);
                    tree.children.iter().find_map(|c| c.element()).cloned()
                },
                10.5,
            )?;
            (w * PT_MM, (h * PT_MM).max(base))
        }
        Inline::Break => (0., base),
    };
    (width.is_finite() && width >= 0. && height.is_finite() && height > 0.).then_some(Atom {
        inline,
        width,
        height: height.max(base),
    })
}
fn atom(inline: Inline, metrics: &(impl PrintMetrics + ?Sized)) -> Option<Atom> {
    atom_with_base(inline, base_line_mm(metrics)?, metrics)
}
/// Last naturally filled line before a terminal field, using the same atoms as
/// local figure bands. No extra right margin is reserved while wrapping prose.
pub(crate) fn last_line_width(content:&[Inline],width:f64,metrics:&(impl PrintMetrics + ?Sized))->Option<f64>{
    let source=atoms(content,metrics)?;let(mut start,mut used)=(0,0.);
    while start<source.len(){
        let(end,_)=line_at_width(&source,start,width)?;
        used=source[start..end].iter().map(|a|a.width).sum();
        if matches!(source[end-1].inline,Inline::Break){used=0.;}
        start=end;
    }
    Some(used)
}
fn atoms(content: &[Inline], metrics: &(impl PrintMetrics + ?Sized)) -> Option<Vec<Atom>> {
    let base = base_line_mm(metrics)?;
    let mut result = Vec::with_capacity(content.len() * 4);
    for inline in content {
        match inline {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                let mut word = String::new();
                for c in text.chars() {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        word.push(c);
                        continue;
                    }
                    if !word.is_empty() {
                        result.push(atom_with_base(
                            text_atom(inline, std::mem::take(&mut word)),
                            base,
                            metrics,
                        )?);
                    }
                    result.push(atom_with_base(
                        text_atom(inline, c.to_string()),
                        base,
                        metrics,
                    )?);
                }
                if !word.is_empty() {
                    result.push(atom_with_base(text_atom(inline, word), base, metrics)?);
                }
            }
            _ => result.push(atom_with_base(inline.clone(), base, metrics)?),
        }
    }
    Some(result)
}
fn inlines(source: &[Atom]) -> Vec<Inline> {
    let mut result = vec![];
    for a in source {
        if matches!(a.inline, Inline::Break) {
            continue;
        }
        match (result.last_mut(), &a.inline) {
            (
                Some(Inline::Text { text, style }),
                Inline::Text {
                    text: next,
                    style: next_style,
                },
            ) if style == next_style => text.push_str(next),
            (
                Some(Inline::StyledText { text, formatting }),
                Inline::StyledText {
                    text: next,
                    formatting: next_format,
                },
            ) if formatting == next_format => text.push_str(next),
            _ => result.push(a.inline.clone()),
        }
    }
    result
}
pub(crate) fn resize_options(value: &Table, width: f64, metrics: &(impl PrintMetrics + ?Sized)) -> Option<Table> {
    if value.role != TableRole::Options || value.caption.is_some() {
        return None;
    }
    let items = value
        .rows
        .iter()
        .flatten()
        .filter(|c| !c.content.is_empty())
        .cloned()
        .collect::<Vec<_>>();
    if items.is_empty()
        || items
            .iter()
            .any(|c| c.header || c.row_span != 1 || c.column_span != 1)
    {
        return None;
    }
    let columns = [4, 2, 1].into_iter().find(|n| {
        *n <= items.len()
            && items.iter().all(|c| {
                c.content.iter().all(|b| match b {
                    Block::Paragraph { content } => {
                        crate::page_fit::single_line(content, width / *n as f64 - 4., metrics)
                    }
                    _ => false,
                })
            })
    })?;
    let rows = items
        .chunks(columns)
        .map(|chunk| {
            let mut row = chunk.to_vec();
            while row.len() < columns {
                row.push(cell(vec![]));
            }
            row
        })
        .collect();
    Some(Table {
        role: TableRole::Options,
        caption: None,
        columns_mm: vec![width / columns as f64; columns],
        rows,
    })
}
fn pieces(
    document: &ExportDocument,
    first: usize,
    end: usize,
    owner: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Piece>> {
    let body_width = document.layout_spec.body_width_mm();
    let mut result = vec![];
    for i in first..end {
        let numbered = document.questions[i].numbered_body_blocks(i + 1);
        let blocks = if i == owner {
            let table=side(&numbered)?;
            let mut blocks=numbered[..numbered.len()-1].to_vec();
            blocks.extend(table.rows[0][0].content.clone());
            blocks
        } else { numbered };
        if blocks.is_empty() {
            return None;
        }
        for (index, b) in blocks.iter().enumerate() {
            let kind = match b {
                Block::Paragraph { content } if !heading(content) => {
                    PieceKind::Text(atoms(content, metrics)?)
                }
                Block::Formula { value } => PieceKind::Text(vec![atom(
                    Inline::Formula {
                        value: value.clone(),
                    },
                    metrics,
                )?]),
                Block::Table { value } if value.role == TableRole::Options => {
                    PieceKind::Options(resize_options(value, body_width, metrics)?)
                }
                _ => return None,
            };
            result.push(Piece {
                question: i,
                key: result.len(),
                gap: if index == 0 {
                    QUESTION_GAP
                } else {
                    PARAGRAPH_GAP
                },
                kind,
            });
        }
    }
    Some(result)
}
fn closes(inline: &Inline) -> bool {
    matches!(inline,Inline::Text{text,..}|Inline::StyledText{text,..} if text.chars().next().is_some_and(|c|"，。、；：！？,.!?;:）)]】》".contains(c)))
}
fn opens(inline: &Inline) -> bool {
    matches!(inline,Inline::Text{text,..}|Inline::StyledText{text,..} if text.chars().last().is_some_and(|c|"（([【《".contains(c)))
}
fn line_at_width(source: &[Atom], start: usize, width: f64) -> Option<(usize, f64)> {
    let mut end = start;
    let mut used = 0.;
    let mut height = 0f64;
    while let Some(a) = source.get(end) {
        if matches!(a.inline, Inline::Break) {
            height = height.max(a.height);
            end += 1;
            break;
        }
        if a.width > width {
            return None;
        }
        if end > start && used + a.width > width {
            break;
        }
        used += a.width;
        height = height.max(a.height);
        end += 1;
    }
    while end < source.len()
        && end > start + 1
        && (closes(&source[end].inline) || opens(&source[end - 1].inline))
    {
        end -= 1;
        height = source[start..end]
            .iter()
            .map(|a| a.height)
            .fold(0f64, f64::max);
    }
    (end > start && height > 0.).then_some((end, height))
}
fn line(source:&[Atom],start:usize,width:f64)->Option<(usize,f64)>{
    line_at_width(source,start,width-INK_GUARD)
}
fn layout_with_width(
    pieces: &[Piece],
    top: Option<f64>,
    panel_height: f64,
    narrow: f64,
    full_width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Row>> {
    let mut rows = vec![];
    let mut y = 0.;
    for piece in pieces {
        match &piece.kind {
            PieceKind::Text(atoms) => {
                let mut start = 0;
                while start < atoms.len() {
                    let gap = if start == 0 { piece.gap } else { 0. };
                    let full = line(atoms, start, full_width)?;
                    // A complete one-line answer paragraph crossing the bottom
                    // of the picture band can follow that atomic band. It must
                    // not inherit a narrow column after the image/caption ends.
                    if start==0&&full.0==atoms.len()
                        &&matches!(atoms.last().map(|a|&a.inline),Some(Inline::AnswerSlot{right_align:Some(_),..}))
                        &&let Some(bottom)=top.map(|t|t+panel_height)
                        &&y<bottom&&y+gap+full.1>=bottom {
                        y=bottom;
                    }
                    let beside = top.is_some_and(|t| {
                        y + gap + full.1 > t + 1e-6 && y < t + panel_height - 1e-6
                    });
                    let (end, height) = if beside {
                        line(atoms, start, narrow)?
                    } else {
                        full
                    };
                    rows.push(Row {
                        question: piece.question,
                        key: piece.key,
                        start,
                        end,
                        top: y,
                        height,
                        gap,
                        side: beside,
                        hard_break: matches!(atoms[end - 1].inline, Inline::Break),
                        content: vec![Block::Paragraph {
                            content: inlines(&atoms[start..end]),
                        }],
                    });
                    y += gap + height;
                    start = end;
                }
            }
            PieceKind::Options(original) => {
                let full = resize_options(original, full_width, metrics)?;
                let h = crate::page_fit::height_mm(
                    &[Block::Table {
                        value: full.clone(),
                    }],
                    full_width,
                    metrics,
                    true,
                )?;
                let beside = top
                    .is_some_and(|t| y + piece.gap + h > t + 1e-6 && y < t + panel_height - 1e-6);
                let value = if beside {
                    resize_options(original, narrow, metrics)?
                } else {
                    full
                };
                let height = crate::page_fit::height_mm(
                    &[Block::Table {
                        value: value.clone(),
                    }],
                    if beside { narrow } else { full_width },
                    metrics,
                    true,
                )?;
                let columns = value.columns_mm.len();
                rows.push(Row {
                    question: piece.question,
                    key: piece.key,
                    start: 0,
                    end: columns,
                    top: y,
                    height,
                    gap: piece.gap,
                    side: beside,
                    hard_break: false,
                    content: vec![Block::Table { value }],
                });
                y += piece.gap + height;
            }
        }
    }
    Some(rows)
}
#[cfg(test)]
fn layout(
    pieces: &[Piece],
    top: Option<f64>,
    panel_height: f64,
    narrow: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Row>> {
    layout_with_width(pieces, top, panel_height, narrow, WIDTH, metrics)
}
/// Minimise borrowed questions, balance both sides, put an odd extra below.
pub(crate) fn borrowing_rank(above: usize, below: usize) -> (usize, usize, bool) {
    (above + below, above.abs_diff(below), above > below)
}
struct Candidate {
    flow: ShortQuestionFlow,
    rank: (bool, usize, usize, bool, usize),
    height: f64,
    restored_tail: f64,
    distance: f64,
}
fn better(a: &Candidate, b: &Candidate) -> bool {
    a.rank
        .cmp(&b.rank)
        .then_with(|| b.restored_tail.total_cmp(&a.restored_tail))
        // Summing identical lines in different fragments can differ by a few
        // floating-point bits; that is not a real height saving.
        .then_with(|| (a.height*1e6).round().total_cmp(&(b.height*1e6).round()))
        .then_with(|| a.distance.total_cmp(&b.distance))
        .is_lt()
}
pub(crate) fn candidate(
    document: &ExportDocument,
    owner: usize,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    candidate_including(document,owner,first,end,owner+1,metrics)
}
/// A composed layout may need a neighbouring question in the actual band.
/// Preserve the ordinary caller's preference for owner-only reflow.
pub(crate) fn candidate_including(
    document:&ExportDocument,owner:usize,first:usize,end:usize,required_end:usize,
    metrics:&(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    if !document.layout_spec.allow_neighbour_borrowing {
        return None;
    }
    let full_width = document.layout_spec.body_width_mm();
    let max_top = document.layout_spec.usable_height_mm();
    let owner_layout = side(&document.questions[owner].blocks)?;
    let width = owner_layout.columns_mm[0];
    if width < document.layout_spec.min_side_prose_mm {
        return None;
    }
    let figure = &owner_layout.rows[0][2].content;
    if pictures(figure) != 1 {
        return None;
    }
    let photo_height = picture_height(figure)?;
    let panel_height =
        crate::page_fit::height_mm(figure, *owner_layout.columns_mm.last()?, metrics, true)?;
    if panel_height > 80. {
        return None;
    }
    let pieces = pieces(document, first, end, owner, metrics)?;
    let natural = layout_with_width(&pieces, None, panel_height, width, full_width, metrics)?;
    let own = natural
        .iter()
        .filter(|r| r.question == owner)
        .collect::<Vec<_>>();
    let own_top = own.first()?.top + own.first()?.gap;
    let own_bottom = own.last()?.bottom();
    let mut tops = natural.iter().map(|r| r.top).collect::<Vec<_>>();
    tops.extend([
        own_top - photo_height / 2. - 1.,
        own_bottom - photo_height / 2. - 1.,
        (own_top + own_bottom) / 2. - photo_height / 2. - 1.,
    ]);
    tops.retain(|y| *y >= 0. && y.is_finite());
    tops.sort_by(f64::total_cmp);
    tops.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let mut pending = std::collections::VecDeque::from(tops);
    let mut seen = std::collections::HashSet::new();
    let mut best: Option<Candidate> = None;
    while let Some(top) = pending.pop_front() {
        if !top.is_finite() || top < 0. || top > max_top || !seen.insert((top * 100.).round() as i64) {
            continue;
        }
        let Some(mut rows) = layout_with_width(&pieces, Some(top), panel_height, width, full_width, metrics) else {
            continue;
        };
        let own = rows
            .iter()
            .filter(|r| r.question == owner)
            .collect::<Vec<_>>();
        let center = top + 1. + photo_height / 2.;
        let own_start = own.first()?.top + own.first()?.gap;
        let own_end = own.last()?.bottom();
        // A detached owner prefix followed by another question in the image
        // band makes a low diagram look as though it belongs to the neighbour.
        // Retain top-aligned borrowing and owner-only local wrapping.
        if top+1.>own_start+1.&&rows.iter().any(|r|r.side&&r.question>owner){
            pending.push_back((own_start-1.).max(0.));continue;
        }
        if center < own_start - 1e-6 || center > own_end + 1e-6 {
            // Reflow can move the owner. Follow the new body boundaries instead
            // of searching only positions measured before neighbour reflow.
            pending.extend(
                [own_start, own_end, (own_start + own_end) / 2.]
                    .map(|y| y - photo_height / 2. - 1.),
            );
            continue;
        }
        let height = rows.last()?.bottom();
        if height < top + panel_height {
            rows.push(Row {
                question: rows.last()?.question,
                key: usize::MAX,
                start: 0,
                end: 0,
                top: height,
                height: top + panel_height - height,
                gap: 0.,
                side: true,
                hard_break: false,
                content: vec![],
            });
        }
        let Some(a) = rows.iter().position(|r| r.side) else {
            continue;
        };
        let b = rows.iter().rposition(|r| r.side).unwrap() + 1;
        let affected_first = rows[a..b].iter().map(|r| r.question).min()?.min(owner);
        let affected_end = rows[a..b].iter().map(|r| r.question).max()?.max(owner) + 1;
        if affected_end<required_end{continue;}
        let origin = rows.iter().find(|r| r.question == affected_first)?.top;
        let last = rows.iter().rfind(|r| r.question < affected_end)?.bottom();
        let (mut above, mut below, mut existing, mut extra) = (0, 0, true, 0);
        for q in affected_first..affected_end {
            let before = natural
                .iter()
                .filter(|r| r.question == q)
                .map(Row::signature)
                .collect::<Vec<_>>();
            let after = rows
                .iter()
                .filter(|r| r.question == q && r.key != usize::MAX)
                .map(Row::signature)
                .collect::<Vec<_>>();
            extra += after.len().saturating_sub(before.len());
            // Rewrapping the owner's own prose does not borrow a neighbour.
            // Its total-height guard still applies below.
            if before != after {
                existing = false;
                if q < owner {
                    above += 1;
                } else if q > owner {
                    below += 1;
                }
            }
        }
        let mut before = 0.;
        let mut known = true;
        for q in affected_first..affected_end {
            if let Some(h) = crate::page_fit::height_mm(
                &document.questions[q].numbered_body_blocks(q + 1),
                full_width,
                metrics,
                false,
            ) {
                before += h + QUESTION_GAP;
            } else {
                known = false;
                break;
            }
        }
        let recovered_answer=rows[b..].iter().any(|r|r.question==owner&&r.content.iter().any(|b|
            matches!(b,Block::Paragraph{content}if matches!(content.last(),Some(Inline::AnswerSlot{right_align:Some(_),..})))));
        // Captions and panel padding alone do not justify absorbing the next
        // question into a frozen band. Its text must share the drawing itself.
        if required_end <= owner + 1 && affected_end > affected_first + 1 && above == 0 && below == 0
            && !rows[a..b].iter().any(|r| r.question != owner && r.key != usize::MAX
                && r.top + r.gap < top + 1. + photo_height && r.bottom() > top + 1.)
        {
            continue;
        }
        let answer_recovery=above==0&&below==0&&recovered_answer;
        let clearance=if answer_recovery{rows[b..].first().map_or(0.,|r|r.height)}else{0.};
        // Ordinary borrowing must save a full line locally. A composed
        // candidate is judged together with its deferred shared picture row;
        // this prose-only prefix must not grow, but need not earn that gain
        // independently of the rest of the complete layout.
        if !known || last - origin > before + clearance + 0.1 || required_end<=owner+1 && !existing && !answer_recovery && before - (last - origin) < 5.5 {
            continue;
        }
        if rows[b - 1].bottom() - rows[a].top > 80. {
            continue;
        }
        let prefix = fragments(&rows[..a])
            .iter()
            .filter(|r| r.question >= affected_first)
            .map(Row::block)
            .collect();
        let suffix = fragments(&rows[b..])
            .iter()
            .filter(|r| r.question < affected_end)
            .map(Row::block)
            .collect();
        let mut picture = figure.clone();
        let offset = (top - rows[a].top).max(0.);
        if offset > 0.001 {
            picture.insert(
                0,
                Block::FlowBox {
                    content: vec![],
                    height_mm: offset,
                    gap_before_mm: 0.,
                },
            );
        }
        let band = fragments(&rows[a..b]);
        let count = band.len();
        let mut grid = vec![];
        for (i, r) in band.iter().enumerate() {
            let mut row = vec![cell(vec![r.block()])];
            if i == 0 {
                let mut gap = cell(vec![]);
                gap.row_span = count as u16;
                let mut image = cell(picture.clone());
                image.row_span = count as u16;
                row.extend([gap, image]);
            }
            grid.push(row);
        }
        let flow = ShortQuestionFlow {
            first: affected_first,
            count: affected_end - affected_first,
            table: Table {
                role: TableRole::FlowGrid,
                caption: None,
                columns_mm: owner_layout.columns_mm.clone(),
                rows: grid,
            },
            prefix,
            suffix,
            owner_offset: owner - affected_first,
            borrowed_above: above,
            borrowed_below: below,
            existing_space: existing,
        };
        let (total, imbalance, up) = borrowing_rank(above, below);
        let current = Candidate {
            flow,
            rank: (!existing&&!answer_recovery, total, imbalance, up, extra),
            height: last - origin,
            restored_tail: if recovered_answer{rows[b..].iter().filter(|r|r.question==owner).map(|r|r.height).sum()}else{0.},
            distance: (center - (own_start + own_end) / 2.).abs(),
        };
        if best.as_ref().is_none_or(|old| better(&current, old)) {
            best = Some(current);
        }
    }
    best.map(|c| c.flow)
        .filter(|f| !(f.count == 1 && f.prefix.is_empty() && f.suffix.is_empty()))
}
fn eligible(q: &crate::ExportQuestion) -> bool {
    q.allow_neighbour_flow
        && q.kind != QuestionKind::Solution
        && !q.starts_new_page()
        && !q.figure_group_start
        && !q.figure_group_end
        && q.answer_lines == 0
}
pub(crate) fn arrange(document: &mut ExportDocument, metrics: &(impl PrintMetrics + ?Sized)) {
    if document.teacher
        || !document.layout_spec.allow_neighbour_borrowing
        || !document.short_flows.is_empty()
    {
        return;
    }
    let pages = crate::page_fit::baseline_pages(document, metrics);
    for owner in 0..document.questions.len() {
        let q = &document.questions[owner];
        if !eligible(q)
            || side(&q.blocks).is_none()
            || pictures(&q.blocks) != 1
            || pages[owner].is_none()
            || document
                .short_flows
                .iter()
                .any(|f| owner < f.first + f.count)
        {
            continue;
        }
        let minimum = document.short_flows.last().map_or(0, |f| f.first + f.count);
        let (mut first, mut end) = (owner, owner + 1);
        let can_borrow = |i: usize| {
            let other = &document.questions[i];
            eligible(other)
                && other.kind == q.kind
                && other.flow_context == q.flow_context
                && pages[i] == pages[owner]
                && pictures(&other.blocks) == 0
        };
        while first > minimum && can_borrow(first - 1) {
            first -= 1;
        }
        while end < document.questions.len() && can_borrow(end) {
            end += 1;
        }
        while first < owner && pieces(document, first, owner, usize::MAX, metrics).is_none() {
            first += 1;
        }
        while end > owner + 1 && pieces(document, owner + 1, end, usize::MAX, metrics).is_none() {
            end -= 1;
        }
        if let Some(flow) = candidate(document, owner, first, end, metrics) {
            document.short_flows.push(flow);
        }
    }
}
pub(crate) fn picture_tail(flow:&ShortQuestionFlow)->bool {
    flow.table.role==TableRole::FlowGrid && flow.suffix.is_empty() && flow.table.rows.len()>1
        && flow.table.rows.last().is_some_and(|row|row.first().is_some_and(|cell|
            matches!(cell.content.as_slice(),[Block::FlowBox{content,..}] if content.is_empty())))
}
fn panel_min_height_mm(blocks: &[Block]) -> f64 {
    let mut height = 0.0;
    let mut index = 0;
    while index < blocks.len() {
        match &blocks[index] {
            Block::FlowBox {
                content,
                height_mm,
                gap_before_mm,
            } if content.is_empty() => {
                height += height_mm + gap_before_mm;
            }
            Block::Figure { value } => {
                height += 1.0 + value.height_mm;
                if matches!(blocks.get(index + 1), Some(Block::Caption { .. })) {
                    height += 0.8 + 9.0 * 1.2 * PT_MM;
                    index += 1;
                }
            }
            Block::Table { value } if value.uses_figure_rows() => {
                for row in &value.rows {
                    let mut row_h = 0.0_f64;
                    for cell in row {
                        row_h = row_h.max(panel_min_height_mm(&cell.content));
                    }
                    height += row_h;
                }
            }
            _ => {}
        }
        index += 1;
    }
    height
}
pub(crate) fn end_clearance_mm(flow: &ShortQuestionFlow) -> f64 {
    if flow.table.role != TableRole::FlowGrid || !flow.suffix.is_empty() {
        return 0.0;
    }
    if picture_tail(flow) {
        if let Some([Block::FlowBox {
            height_mm,
            gap_before_mm,
            ..
        }]) = flow
            .table
            .rows
            .last()
            .and_then(|row| row.first())
            .map(|cell| cell.content.as_slice())
        {
            return (*height_mm + *gap_before_mm).max(0.0);
        }
    }
    let mut left_height = 0.0;
    for row in &flow.table.rows {
        let Some(first) = row.first() else {
            return 0.0;
        };
        if first.content.is_empty() {
            return 0.0;
        }
        for block in &first.content {
            let Block::FlowBox {
                content,
                height_mm,
                gap_before_mm,
            } = block
            else {
                return 0.0;
            };
            if content.is_empty() {
                return 0.0;
            }
            left_height += height_mm + gap_before_mm;
        }
    }
    let panel_height = flow
        .table
        .rows
        .first()
        .map(|row| {
            row.iter()
                .skip(1)
                .map(|cell| panel_min_height_mm(&cell.content))
                .fold(0.0_f64, f64::max)
        })
        .unwrap_or(0.0);
    (panel_height - left_height).max(0.0)
}
/// Two independent picture panels opposite a two-question text stack. This is
/// an atomic candidate already checked against the joint whole-paper budget,
/// rather than a local single-picture borrowing band.

pub(crate) fn can_follow_flow(document:&ExportDocument,flow:&ShortQuestionFlow)->bool {
    let owner=&document.questions[flow.first+flow.owner_offset];
    can_follow_parts(document.teacher,flow,owner,document.questions.get(flow.first+flow.count))
}
pub(crate) fn can_follow_parts(teacher:bool,flow:&ShortQuestionFlow,owner:&crate::ExportQuestion,next:Option<&crate::ExportQuestion>)->bool {
    if teacher || end_clearance_mm(flow) + 1e-6 < QUESTION_GAP {return false;}
    let Some(next)=next else{return false;};
    next.kind!=QuestionKind::Solution && next.kind==owner.kind && next.flow_context==owner.flow_context
        && next.allow_neighbour_flow && next.answer_lines==0 && !next.starts_new_page()
        && !next.blocks.is_empty() && !matches!(next.blocks.first(),Some(Block::Paragraph{content})if heading(content))
        && next.blocks.iter().all(|b|match b{
            Block::Paragraph{..}|Block::Formula{..}=>true,
            Block::Table{value}=>value.role==TableRole::Options&&value.caption.is_none()&&!value.is_picture_options(),_=>false})
}
pub(crate) fn joins_after_flow(document:&ExportDocument,index:usize)->bool {
    !document.short_flows.iter().any(|f|f.first==index)
        && document.short_flows.iter().any(|f|f.first+f.count==index&&can_follow_flow(document,f))
}
pub(crate) fn body(flow: &ShortQuestionFlow,trim_tail:bool) -> Vec<Block> {
    let mut result = flow.prefix.clone();
    let mut table=flow.table.clone();
    if trim_tail && picture_tail(flow){
        // The spanning picture already supplies the actual minimum height.
        // Its conservative planning tail must not become an extra blank row.
        table.rows.pop();let count=table.rows.len();
        for(index,row)in table.rows.iter_mut().enumerate(){for cell in row{
            cell.row_span=cell.row_span.min((count-index)as u16);
        }}
    }
    result.push(Block::Table {
        value: table,
    });
    result.extend(flow.suffix.clone());
    result
}
pub(crate) fn groups(document: &ExportDocument) -> Vec<(usize, usize, Vec<Block>)> {
    let mut result = vec![];
    let mut first = 0;
    while first < document.questions.len() {
        if let Some(flow) = document.short_flows.iter().find(|f| f.first == first) {
            result.push((first, first + flow.count, body(flow,can_follow_flow(document,flow))));
            first += flow.count;
        } else {
            let q = &document.questions[first];
            let mut body = q.numbered_body_blocks(first + 1);
            if !document.teacher && q.kind == QuestionKind::Solution && q.answer_lines > 0 {
                body.push(Block::AnswerSpace {
                    lines: q.answer_lines,
                });
            }
            result.push((first, first + 1, body));
            first += 1;
        }
    }
    result
}
#[cfg(test)]
mod tests {
    #[test]
    fn only_a_complete_answer_line_crossing_the_band_bottom_gets_clearance(){
        use super::*;
        struct Metrics;
        impl PrintMetrics for Metrics{
            fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{Some(s.chars().count()as f64*f)}
            fn text_height_pt(&self,_:&str,f:f64)->Option<f64>{Some(f)}
            fn math_size_pt(&self,_:&export_tree::Node,_:f64)->Option<(f64,f64)>{None}
            fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
        }
        for (panel,answer,long,release) in [(7.,true,false,true),(9.,true,false,true),(20.,true,false,false),(9.,false,false,false),(9.,true,true,false)]{
            let first=Inline::Text{text:"完整条件".into(),style:crate::TextStyle::Normal};
            let mut tail=vec![Inline::Text{text:"指定结果".repeat(if long{30}else{1}),style:crate::TextStyle::Normal}];
            if answer{tail.push(Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:Some(Default::default())});}
            let pieces=[Piece{question:0,key:0,gap:0.,kind:PieceKind::Text(atoms(&[first],&Metrics).unwrap())},Piece{question:0,key:1,gap:2.,kind:PieceKind::Text(atoms(&tail,&Metrics).unwrap())}];
            let rows=layout(&pieces,Some(0.),panel,130.,&Metrics).unwrap();
            assert_eq!(!rows[1].side,release,"panel {panel}, answer {answer}, long {long}");
            if release{assert!((rows[1].top-panel).abs()<1e-8);}
        }
    }
    #[test]
    fn borrowing_counts_balance_and_tie_towards_below() {
        for total in 1usize..=5 {
            let mut choices = (0..=total)
                .map(|above| (above, total - above))
                .collect::<Vec<_>>();
            choices.sort_by_key(|(a, b)| super::borrowing_rank(*a, *b));
            assert_eq!(choices[0], (total / 2, total - total / 2));
        }
        let mut two = vec![(2, 0), (0, 2), (1, 1)];
        two.sort_by_key(|(a, b)| super::borrowing_rank(*a, *b));
        assert_eq!(two, vec![(1, 1), (0, 2), (2, 0)]);
    }
}
