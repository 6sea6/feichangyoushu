//! File counts reflect committed outputs; percentages reflect completed work.
use serde_json::{Value,json};
pub(crate) struct ExportProgress{
    total:usize,completed:usize,current:usize,format:String,filename:String,
    local:u8,overall:u8,items:(usize,usize),
}
impl ExportProgress{
    pub fn new(total:usize,format:&str)->Self{Self{total:total.max(1),completed:0,current:0,format:format.into(),filename:String::new(),local:0,overall:1,items:(0,0)}}
    pub fn begin(&mut self,index:usize,filename:&str){self.current=index+1;self.filename=filename.into();self.local=0;self.items=(0,0);}
    pub fn stage(&mut self,percent:u8,items:Option<(usize,usize)>)->(u8,Value){
        self.local=self.local.max(percent.min(99));self.items=items.unwrap_or((0,0));self.snapshot()
    }
    pub fn saved(&mut self)->(u8,Value){self.completed=self.current.min(self.total);self.local=0;self.items=(0,0);self.snapshot()}
    fn snapshot(&mut self)->(u8,Value){
        self.overall=self.overall.max(((self.completed*100+usize::from(self.local))/self.total).min(99)as u8);
        (self.overall,json!({"format":self.format,"completed_files":self.completed,"total_files":self.total,"current_file":self.current,"filename":self.filename,"items_done":self.items.0,"items_total":self.items.1}))
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn batch_progress_never_restarts_or_counts_an_unsaved_file(){
        let mut p=ExportProgress::new(2,"docx");p.begin(0,"一.docx");
        let(a,d)=p.stage(70,Some((7,10)));assert_eq!(a,35);assert_eq!(d["completed_files"],0);assert_eq!(d["items_done"],7);
        assert_eq!(p.stage(10,None).0,35);let(b,d)=p.saved();assert_eq!(b,50);assert_eq!(d["completed_files"],1);
        p.begin(1,"二.docx");assert_eq!(p.stage(10,None).0,55);let(c,d)=p.stage(95,None);assert_eq!(c,97);assert_eq!(d["completed_files"],1);
        let(c,d)=p.saved();assert_eq!(c,99);assert_eq!(d["completed_files"],2);
    }
    #[test]fn a_single_file_stays_unsaved_through_preparation_and_rendering(){
        let mut p=ExportProgress::new(1,"pdf");p.begin(0,"试卷.pdf");
        for percent in [5,25,50,85,95]{let(v,d)=p.stage(percent,Some((2,3)));assert_eq!(v,percent);assert_eq!(d["completed_files"],0);}
        assert_eq!(p.saved().1["completed_files"],1);
    }
}
