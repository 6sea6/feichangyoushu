//! Small affirmative relation grammar. Entity names are used to bind roles, never as
//! cross-question evidence. Undirected segments and symmetric predicates are canonical.
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Segment(pub String, pub String);
// A point is a lexical token, not a character. Prime glyphs and optional
// underscore subscripts are equivalent spellings; suffixes remain identity.
const POINT: &str = r"[A-Z](?:_?[0-9]+)?['′]*";
fn point(s: &str) -> String { s.replace('_', "").replace('′', "'") }
fn boundary(s: &str, m: regex::Match<'_>) -> bool {
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '\'' | '′');
    !s[..m.start()].chars().next_back().is_some_and(token)
        && !s[m.end()..].chars().next().is_some_and(token)
}
impl Segment {
    fn parse(s: &str) -> Self {
        static TOKENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(POINT).unwrap());
        let mut c = TOKENS.find_iter(s).map(|m| point(m.as_str()));
        Self::new(c.next().unwrap(), c.next().unwrap())
    }
    fn new(a: String, b: String) -> Self { if a <= b { Self(a,b) } else { Self(b,a) } }
    fn has(&self, p: &str) -> bool { self.0 == p || self.1 == p }
    fn other(&self, p: &str) -> &str { if self.0 == p { &self.1 } else { &self.0 } }
}
fn pair(a: Segment, b: Segment) -> (Segment, Segment) {
    if a <= b { (a, b) } else { (b, a) }
}
#[derive(Default, Debug)]
pub(super) struct Relations {
    pub equal: BTreeSet<(Segment, Segment)>,
    pub perpendicular: BTreeSet<(Segment, Segment)>,
    pub parallel: BTreeSet<(Segment, Segment)>,
    pub midpoints: BTreeSet<(String, Segment)>,
    pub on_segments: BTreeSet<(String, Segment)>,
    pub extensions: BTreeSet<(String, Segment, String)>,
    pub collinear: BTreeSet<Vec<String>>,
}
impl Relations {
    pub fn parse(s: &str) -> Self {
        static BINARY: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(
            r"(?:线段)?({POINT}{POINT})(=|等于|⊥|垂直于?|∥|平行于?)(?:线段)?({POINT}{POINT})")).unwrap());
        static EQUAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(
            r"(?:线段)?({POINT}{POINT})(?:和|与)(?:线段)?({POINT}{POINT})(?:的长度|长度)?(?:相等|等长)")).unwrap());
        static MID: LazyLock<Vec<Regex>> = LazyLock::new(|| [
            format!(r"({POINT})(?:是|为)(?:边|线段)?({POINT}{POINT})(?:的)?中点"),
            format!(r"(?:边|线段)?({POINT}{POINT})(?:的)?中点(?:是|为)?({POINT})"),
            format!(r"({POINT})(?:把|将)(?:线段|边)?({POINT}{POINT})分(?:成|为)(?:长度)?(?:相等的?两段|两条相等的线段|两段相等的线段)"),
            format!(r"({POINT})平分(?:线段|边)({POINT}{POINT})"),
        ].iter().map(|s|Regex::new(s).unwrap()).collect());
        static ON: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(
            r"({POINT})(?:在|是)(?:边|线段)?({POINT}{POINT})(?:边)?(?:的)?(延长线)?上")).unwrap());
        static LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(
            r"({POINT}(?:[,、和与]?{POINT}){{2,}})(?:三点|各点)?(?:在同一直线上|共线)")).unwrap());
        let mut out = Self::default();
        for c in BINARY.captures_iter(s) {
            if !boundary(s,c.get(0).unwrap()) { continue; }
            let p = pair(Segment::parse(&c[1]), Segment::parse(&c[3]));
            match &c[2] {
                "=" | "等于" => { out.equal.insert(p); }
                "⊥" | "垂直" | "垂直于" => { out.perpendicular.insert(p); }
                _ => { out.parallel.insert(p); }
            }
        }
        for c in EQUAL.captures_iter(s) {
            if boundary(s,c.get(0).unwrap()) { out.equal.insert(pair(Segment::parse(&c[1]),Segment::parse(&c[2]))); }
        }
        for (i, rule) in MID.iter().enumerate() {
            for c in rule.captures_iter(s) {
                if !boundary(s,c.get(0).unwrap()) { continue; }
                let (name, edge) = if i == 1 { (&c[2], &c[1]) } else { (&c[1], &c[2]) };
                let p = point(name);
                let edge = Segment::parse(edge);
                if !edge.has(&p) {
                    out.midpoints.insert((p.clone(), edge.clone()));
                    out.on_segments.insert((p, edge));
                }
            }
        }
        for c in ON.captures_iter(s) {
            if !boundary(s,c.get(0).unwrap()) { continue; }
            let p = (point(&c[1]), Segment::parse(&c[2]));
            // Incidence is undirected; "BC的延长线" additionally preserves the
            // far endpoint C. Reversing an extension's direction is not equivalent.
            if c.get(3).is_some() {
                let end = Regex::new(POINT).unwrap().find_iter(&c[2]).last().map(|m|point(m.as_str())).unwrap();
                out.extensions.insert((p.0,p.1,end));
            }
            else { out.on_segments.insert(p); }
        }
        for c in LINE.captures_iter(s) {
            if !boundary(s,c.get(0).unwrap()) { continue; }
            let points: BTreeSet<_> = Regex::new(POINT).unwrap().find_iter(&c[1]).map(|m|point(m.as_str())).collect();
            out.collinear.insert(points.into_iter().collect());
        }
        // Incidence alone is not a midpoint, nor is equal length alone. Both
        // must bind the same internal point and the two endpoints of a segment.
        for (d, edge) in &out.on_segments {
            if !edge.has(d) && out.equal.contains(&pair(
                Segment::new(edge.0.clone(),d.clone()),Segment::new(d.clone(),edge.1.clone()))) {
                out.midpoints.insert((d.clone(),edge.clone()));
            }
        }
        out
    }
    pub fn proves_median_altitude(&self, conclusion: &Self) -> bool {
        self.equal.iter().any(|(a,b)| [&a.0,&a.1].into_iter().filter(|v| b.has(v)).any(|v| {
            let base = Segment::new(a.other(v).into(),b.other(v).into());
            self.midpoints.iter().any(|(m,edge)| edge == &base
                && conclusion.perpendicular.contains(&pair(Segment::new(v.clone(),m.clone()),base.clone())))
        }))
    }
    pub fn hl_application(&self, givens:&str, task:&str)->bool {
        static TRI:LazyLock<Regex>=LazyLock::new(||Regex::new(&format!(r"△({POINT})({POINT})({POINT})")).unwrap());
        static ANGLES:LazyLock<Regex>=LazyLock::new(||Regex::new(&format!(r"(?:∠{POINT}=)+90(?:°|∘)")).unwrap());
        static VERTEX:LazyLock<Regex>=LazyLock::new(||Regex::new(&format!(r"∠({POINT})")).unwrap());
        let right:BTreeSet<_>=ANGLES.find_iter(givens).flat_map(|m|VERTEX.captures_iter(m.as_str()).map(|c|point(&c[1])).collect::<Vec<_>>()).collect();
        let triangles=TRI.captures_iter(task).map(|c|[point(&c[1]),point(&c[2]),point(&c[3])]).collect::<Vec<_>>();
        let mut candidates=vec![];
        for t in triangles {
            for i in 0..3 {
                let (v,a,b)=(&t[i],&t[(i+1)%3],&t[(i+2)%3]);
                let legs=[Segment::new(v.clone(),a.clone()),Segment::new(v.clone(),b.clone())];
                if right.contains(v) || self.perpendicular.contains(&pair(legs[0].clone(),legs[1].clone())) {
                    candidates.push((Segment::new(a.clone(),b.clone()),legs));
                }
            }
        }
        candidates.iter().enumerate().any(|(i,(h,l))|candidates.iter().skip(i+1).any(|(k,m)|
            (h==k || self.equal.contains(&pair(h.clone(),k.clone())))
                && l.iter().any(|a|m.iter().any(|b|a==b || self.equal.contains(&pair(a.clone(),b.clone()))))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symmetric_relations_and_midpoint_roles_are_not_word_order_dependent() {
        let a=Relations::parse("AB=AC,D是BC的中点,AD⊥BC,E在BC延长线上,A、B、C共线");
        let b=Relations::parse("CA=BA,CB的中点为D,CB⊥DA,E在CB延长线上,C、A、B共线");
        assert_eq!(a.equal,b.equal);assert_eq!(a.midpoints,b.midpoints);
        assert_eq!(a.perpendicular,b.perpendicular);assert_ne!(a.extensions,b.extensions);
        assert_eq!(a.collinear,b.collinear);
        assert!(a.proves_median_altitude(&b));
        assert!(!Relations::parse("AB=AC,D是AC的中点").proves_median_altitude(&b));
    }
    #[test]
    fn lexical_points_keep_primes_and_subscripts_and_equal_language() {
        for (mid, end) in [("D'","D′"),("D_1","D1"),("D12'","D_12′")] {
            for equal in ["AB=AC","CA=BA","AB和AC的长度相等","AB与AC相等","线段AB等于线段AC"] {
                for clause in [format!("{mid}是BC的中点"),format!("{mid}将BC分为长度相等的两段"),format!("{mid}把线段BC分成相等的两段"),format!("BC的中点为{mid}"),format!("{mid}平分线段BC")] {
                    let givens=Relations::parse(&format!("{equal},{clause}"));
                    assert!(givens.proves_median_altitude(&Relations::parse(&format!("BC⊥A{end}"))),"{equal},{clause}");
                    assert!(!givens.proves_median_altitude(&Relations::parse("AD⊥BC")));
                }
            }
        }
        assert!(Relations::parse("Rt=AB,MAB=AC,AB=ACt").equal.is_empty());
    }
}
