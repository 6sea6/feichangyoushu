//! Offline rough recall only. Scores are not automatic teaching judgements.
use super::*;
use std::collections::HashSet;
fn tokens(s:&str)->BTreeMap<String,f64>{
    // Stable summation order also stabilizes BM25 scores at ties across batches.
    // Extract Chinese bigrams plus normalized structural math motifs (never choice letters or raw numbers).
    let mut out=BTreeMap::new();let mut prior=None;
    for c in s.chars(){
        if ('\u{3400}'..='\u{9fff}').contains(&c) {
            if let Some(p)=prior {*out.entry(format!("{p}{c}")).or_insert(0.)+=1.;}
            prior=Some(c);
        }else{prior=None;}
    }
    for (tag,pat) in [
        ("#pow2","^(2)"),("#pow2","²"),("#pow3","^(3)"),("#pow3","³"),("#pow4","^(4)"),
        ("#sqrt","√"),("#frac",")/("),("#prod",")("),("#sqbin",")^(2)"),("#sqbin",")²"),
        ("#perp","⊥"),("#para","∥"),("#cong","≌"),("#cong","≅"),
        ("#ang30","30°"),("#ang45","45°"),("#ang60","60°"),("#ang90","90°"),("#ang120","120°"),
    ] {
        let count=s.matches(pat).count();
        if count>0 {*out.entry(tag.into()).or_insert(0.)+=count as f64;}
    }
    for word in s.split(|c:char|!c.is_ascii_alphabetic()) {
        if matches!(word,"SSS"|"SAS"|"ASA"|"AAS"|"HL"|"Rt"|"sin"|"cos"|"tan") {
            *out.entry(format!("#{word}")).or_insert(0.)+=1.;
        }
    }
    out
}
impl Workspace {
    pub fn retrieval_candidates(&self,ids:&[i64],top_k:usize)->Result<Value,CoreError>{
        if !(1..=100).contains(&top_k){return Err(invalid("top-k须在1至100之间"));}
        let db=self.connection()?;let (profiles,_)=read_profiles(&db)?;
        let assets=self.config().assets_path();
        let mut documents=BTreeMap::new();let mut terms=BTreeMap::new();
        for (&id,p) in &profiles {
            let Some(d)=read::<StoredDraft>(&db,"solution_drafts",&p.source_key)? else{continue;};
            if !matches!(d.state.as_str(),"pending"|"adopted") || d.profile_revision!=p.profile_revision
                || d.content_digest!=p.content_digest {continue;}
            let q=question_record(&db,id)?;
            let solution=semantic_text(&d.draft.html);
            let mut recall_text=solution.clone();
            for part in &p.parts {
                if !part.solution_summary.is_empty() {
                    recall_text.push(' ');
                    recall_text.push_str(&part.solution_summary);
                }
            }
            terms.insert(id,tokens(&recall_text));
            documents.insert(id,json!({"id":id,"source_key":p.source_key,"content_digest":p.content_digest,"asset_hashes":p.asset_hashes,
                "stem_text":semantic_text(&quality::source_html(&q)),"solution_text":solution,
                "approved_images":p.asset_hashes.keys().map(|n|assets.join(n.trim_start_matches("/assets/")).to_string_lossy().to_string()).collect::<Vec<_>>(),
                "domain":domain(p),"curriculum_nodes":p.curriculum_nodes,
                "parts":p.parts.iter().map(|x|json!({"scope":x.scope,"goal":x.goal,"model_id":x.model_id,"secondary_models":x.secondary_models,"solution_summary":x.solution_summary,"taxonomy_intents":x.taxonomy_intents})).collect::<Vec<_>>()}));
        }
        let n=documents.len() as f64;
        let mut postings:HashMap<String,Vec<(i64,f64)>>=HashMap::new();
        let mut lengths=BTreeMap::new();
        for (&id,words) in &terms{
            lengths.insert(id,words.values().sum::<f64>());
            for (w,tf) in words{postings.entry(w.clone()).or_default().push((id,*tf));}
        }
        let avg=(lengths.values().sum::<f64>()/n.max(1.)).max(1.);
        let selected=if ids.is_empty(){documents.keys().copied().collect::<Vec<_>>()}else{ids.to_vec()};
        let mut models_by_id=HashMap::new();
        let mut buckets=HashMap::new();
        for &id in documents.keys(){
            let p=&profiles[&id];
            let models=p.parts.iter().flat_map(|x|x.model_id.iter().chain(&x.secondary_models))
                .map(String::as_str).filter(|&s|s!="composite_unassigned").collect::<HashSet<_>>();
            for &model in &models { buckets.entry((domain(p),model)).or_insert_with(Vec::new).push(id); }
            models_by_id.insert(id,models);
        }
        let mut sources=vec![];
        for id in selected {
            let Some(p)=profiles.get(&id).filter(|_|documents.contains_key(&id))else{continue;};
            let mut scores:HashMap<i64,f64>=HashMap::new();
            for w in terms[&id].keys() {
                let hits=&postings[w];let idf=(1.+(n-hits.len() as f64+0.5)/(hits.len() as f64+0.5)).ln();
                for &(other,tf) in hits{
                    if other!=id && domain(p)==domain(&profiles[&other]){
                        *scores.entry(other).or_default()+=idf*tf*2.2/(tf+1.2*(0.25+0.75*lengths[&other]/avg));
                    }
                }
            }
            let pm=&models_by_id[&id];
            for &model in pm {
                for &other in &buckets[&(domain(p),model)] {
                    if other!=id {scores.entry(other).or_default();}
                }
            }
            let mut ranked=std::collections::BinaryHeap::new();
            for (other,lexical) in scores {
                let b=&profiles[&other];
                let mut signals=vec![];
                let same_model=!pm.is_disjoint(&models_by_id[&other]);
                let same_goal=p.parts.iter().any(|x|b.parts.iter().any(|y|models::normalize_goal(&x.goal)==models::normalize_goal(&y.goal)));
                let same_node=p.curriculum_nodes.iter().any(|n|b.curriculum_nodes.contains(n));
                if same_model{signals.push("模型交集");}if same_goal{signals.push("目标相同");}if same_node{signals.push("教材节点相同");}

                if lexical==0. && !same_model{continue;}
                let score=lexical+(if same_model{8.}else{0.})+(if same_goal{1.5}else{0.})+(if same_node{1.}else{0.});
                if lexical>0.{signals.push("解析BM25");}
                // All scores are finite and nonnegative. Largest heap key is the worst hit.
                ranked.push((std::cmp::Reverse(score.to_bits()),other,signals));
                if ranked.len()>top_k {ranked.pop();}
            }

            sources.push(json!({"id":id,"candidates":ranked.into_sorted_vec().into_iter().map(|(std::cmp::Reverse(bits),id,signals)|json!({"id":id,"score":f64::from_bits(bits),"signals":signals})).collect::<Vec<_>>()}));
        }
        Ok(json!({"format":"math-bank-candidates","version":1,"top_k":top_k,"judgement_required":true,"documents":documents.values().collect::<Vec<_>>(),"sources":sources}))
    }
}
