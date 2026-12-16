//! Remove trial tightening that the actual output reader does not need.
use super::*;

struct Positions {
    pages: usize,
    body: Vec<Vec<usize>>,
    reading: Vec<Vec<(usize,usize)>>,
    pictures: Vec<Vec<usize>>,
}
fn positions(d:&ExportDocument,es:&[Entry],m:&(impl PrintMetrics + ?Sized),office:bool,bottom:f64)->Option<Positions>{
    let usable = d.layout_spec.usable_height_mm();
    let mut cursor=initial(d,m)?[usize::from(!office)];
    let mut boundary_page=1;
    let mut result=Positions{pages:cursor.page,body:vec![],reading:vec![],pictures:vec![]};
    for e in es{
        let mut body=cursor;let mut pages=vec![];let mut reading=vec![];
        let content=units(d,*e,office,m)?;
        let reading_len=units_with_tail(d,*e,office,m,false)?.len();
        // Working lines may continue naturally during fitting. Restoration must
        // preserve that accepted continuation: spilling an additional line can
        // lower the next page's first question without changing its page number.
        for (index,unit) in content.iter().enumerate(){
            body.advance_in_page(&[*unit],usable,bottom)?;
            if unit.page_break{boundary_page=body.page;}
            if !unit.space&&!unit.page_break&&unit.height>0.{
                pages.push(body.page);if index<reading_len{reading.push((body.page,body.page-boundary_page));}
            }
        }
        result.body.push(pages);
        result.reading.push(reading);
        result.pictures.push(cursor.advance_in_page(&content,usable,bottom)?);
    }
    result.pages=cursor.page;Some(result)
}
fn retains(d:&ExportDocument,es:&[Entry],m:&(impl PrintMetrics + ?Sized),office:bool,kept:&[Positions;2])->bool{
    [SAFE_BOTTOM,PHYSICAL_BOTTOM].into_iter().zip(kept).all(|(bottom,kept)|positions(d,es,m,office,bottom).is_some_and(|next|next.pages<=kept.pages
        &&next.body.iter().zip(&kept.body).all(|(a,b)|a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|a<=b))
        &&next.pictures.iter().zip(&kept.pictures).all(|(a,b)|a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|a<=b))))
}
fn sizes(d:&ExportDocument,e:Entry)->Vec<(f64,f64)>{
    let mut pictures=vec![];for q in &d.questions[e.first..e.end]{collect_pictures(&q.blocks,&mut pictures);}
    pictures.into_iter().map(|p|(p.width_mm,p.height_mm)).collect()
}
fn grow<'a>(bs:&mut [Block],original:&mut impl Iterator<Item=&'a crate::Figure>,percent:u8,width:f64,min_ratio:f64){
    for b in bs{match b{
        Block::Figure{value}=>{
            let reference=original.next().unwrap();
            let ratio=value.width_mm/reference.width_mm;
            if ratio>=min_ratio-1e-6&&ratio<1.-1e-6&&(value.height_mm/reference.height_mm-ratio).abs()<1e-6{
                // Keep the chosen columns and frozen bands. Restoring an image
                // must not overflow a column built by the preceding planner.
                let wanted=(f64::from(percent)/100.).min(width/reference.width_mm).min(1.).max(ratio);
                if wanted>ratio+1e-8{value.width_mm=reference.width_mm*wanted;value.height_mm=reference.height_mm*wanted;}
            }
        },
        Block::Table{value}=>for row in &mut value.rows{
            let mut column=0;
            for cell in row{
                let span=cell.column_span as usize;
                let cell_width=value.columns_mm.get(column..column+span).map(|c|c.iter().sum()).unwrap_or(width);
                column+=span;grow(&mut cell.content,original,percent,cell_width,min_ratio);
            }
        },_=>{}
    }}
}
fn image_trial(d:&ExportDocument,natural:&ExportDocument,e:Entry,percent:u8)->ExportDocument{
    let body_width = d.layout_spec.body_width_mm();
    let min_ratio = f64::from(d.layout_spec.auto_picture_scale_range.0) / 100.0;
    let mut trial=d.clone();let mut reference=vec![];
    for q in &natural.questions[e.first..e.end]{collect_pictures(&q.blocks,&mut reference);}
    let mut reference=reference.into_iter();
    for q in &mut trial.questions[e.first..e.end]{grow(&mut q.blocks,&mut reference,percent,body_width,min_ratio);}
    trial
}
fn spacing_trial(d:&ExportDocument,e:Entry,percent:u8)->ExportDocument{
    let max_red = d.layout_spec.max_spacing_reduction_pct;
    let mut trial=d.clone();
    for q in &mut trial.questions[e.first..e.end]{
        let current=q.spacing_reduction.max(if q.compact_spacing{max_red}else{0});
        q.spacing_reduction=current.min(percent);q.compact_spacing=false;
    }
    trial
}
pub(super) fn restore_unused(d:&mut ExportDocument,original:&ExportDocument,m:&(impl PrintMetrics + ?Sized),office:bool,reserved:&[(usize,usize)])->Value{
    let es=entries(d);
    let max_red = d.layout_spec.max_spacing_reduction_pct;
    let min_scale = d.layout_spec.auto_picture_scale_range.0;
    let Some(kept)=[SAFE_BOTTOM,PHYSICAL_BOTTOM].into_iter().map(|bottom|positions(d,&es,m,office,bottom)).collect::<Option<Vec<_>>>().and_then(|v|v.try_into().ok())else{return json!({"status":"fallback","reason":"unknown-output-geometry"});};
    let kept:[Positions;2]=kept;
    let allowed=|e:Entry|d.student_front()&&!reserved.iter().any(|(first,end)|*first<e.end&&*end>e.first)&&!d.short_flows.iter().any(|f|f.first<e.end&&f.first+f.count>e.first)
        &&d.questions[e.first..e.end].iter().all(|q|q.tail_policy!=crate::TailPolicy::Protected&&!q.starts_new_page()&&safe_blocks(&q.blocks)&&!visible_heading(&q.blocks));
    let mut allowed=es.iter().copied().map(allowed).collect::<Vec<_>>();
    let mut natural=d.clone();
    let known_sizes=restore_picture_sizes(&original.questions,&mut natural.questions);
    if !known_sizes{return json!({"status":"fallback","reason":"unknown-picture-sequence"});}
    for q in &mut natural.questions{q.compact_spacing=false;q.spacing_reduction=0;}
    // A successful recovery reserves its whole feeding page, not just the
    // target's predicted page number. Reader rounding can otherwise spill a
    // working line, lower the following page's entrance, and displace a later
    // picture that our conservative model already predicts on another page.
    let Some(uncompacted)=[SAFE_BOTTOM,PHYSICAL_BOTTOM].into_iter().map(|bottom|positions(&natural,&es,m,office,bottom)).collect::<Option<Vec<_>>>()else{return json!({"status":"fallback","reason":"unknown-original-geometry"});};
    // Hard page boundaries restart the comparison. A preceding recovery may
    // renumber later pages without making their own compression useful.
    // Preserve recoveries made by either established conservative checks or the
    // final physical supplement; restoration cannot trade one budget for the other.
    let recovery_pages=kept.iter().zip(&uncompacted).flat_map(|(kept,uncompacted)|kept.reading.iter().zip(&uncompacted.reading).flat_map(|(a,b)|a.iter().zip(b).filter_map(|((page,a),(_,b))|(a<b).then_some(*page)))).collect::<HashSet<_>>();
    for (at,allow) in allowed.iter_mut().enumerate(){
        if kept.iter().zip(&uncompacted).any(|(kept,uncompacted)|kept.body[at].iter().chain(&uncompacted.body[at]).any(|p|recovery_pages.contains(p))){*allow=false;}
    }
    let mut images=vec![];let mut spacing=vec![];
    // Pictures take priority over decorative gaps. Each search is bounded and
    // keeps every recovered body/formula/picture and working-line page in the
    // actual reader.
    if known_sizes{for (at,e)in es.iter().copied().enumerate(){
        if !allowed[at]||!d.questions[e.first..e.end].iter().all(|q|q.tail_policy==crate::TailPolicy::AutoFigures&&q.answer_lines==0){continue;}
        let before=sizes(d,e);let full=sizes(&natural,e);
        if !before.iter().zip(&full).any(|(a,b)|a.0<b.0-1e-6){continue;}
        let mut lo=min_scale;
        let trial=image_trial(d,&natural,e,100);
        if retains(&trial,&es,m,office,&kept){lo=100;}else{let mut hi=99;while lo<hi{
            let mid=(lo+hi+1)/2;
            if retains(&image_trial(d,&natural,e,mid),&es,m,office,&kept){lo=mid;}else{hi=mid-1;}
        }}
        let trial=image_trial(d,&natural,e,lo);
        if sizes(&trial,e)!=before&&retains(&trial,&es,m,office,&kept){
            images.push(json!({"first_question":e.first+1,"last_question":e.end,"before_mm":before,"after_mm":sizes(&trial,e)}));*d=trial;
        }
    }}
    for (at,e)in es.iter().copied().enumerate(){
        let old=d.questions[e.first..e.end].iter().map(|q|q.spacing_reduction.max(if q.compact_spacing{max_red}else{0})).collect::<Vec<_>>();
        if !allowed[at]||old.iter().all(|p|*p==0){continue;}
        let mut hi=*old.iter().max().unwrap();
        let trial=spacing_trial(d,e,0);
        if retains(&trial,&es,m,office,&kept){hi=0;}else{let mut lo=1;while lo<hi{
            let mid=(lo+hi)/2;
            if retains(&spacing_trial(d,e,mid),&es,m,office,&kept){hi=mid;}else{lo=mid+1;}
        }}
        if hi<*old.iter().max().unwrap(){
            *d=spacing_trial(d,e,hi);
            spacing.push(json!({"first_question":e.first+1,"last_question":e.end,"before_percent":old,"after_percent":d.questions[e.first..e.end].iter().map(|q|q.spacing_reduction).collect::<Vec<_>>()}));
        }
    }
    let mut recovery_pages=recovery_pages.into_iter().collect::<Vec<_>>();recovery_pages.sort_unstable();
    json!({"status":"measured","profile":if office{"word-auto-lines"}else{"pdf-css-lines"},"before_pages":kept[1].pages,"after_pages":positions(d,&es,m,office,PHYSICAL_BOTTOM).unwrap().pages,"retained_recovery_pages":recovery_pages,"reserved_joint_ranges":reserved,"pictures":images,"spacing":spacing,"source_sizes_known":known_sizes})
}
