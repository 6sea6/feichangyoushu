// Scoped to one catalogue revision and workspace. Failed reads remain retryable.
export function createCatalogCache<Catalog, Question>(readCatalog:()=>Promise<Catalog>,readQuestion:(id:number)=>Promise<Question>){
 let catalogRequest:Promise<Catalog>|undefined;
 const questions=new Map<number,Question>();
 const pending=new Map<number,Promise<Question>>();
 const queue:(()=>Promise<void>)[]=[];
 let running=0;
 const peek=(id:number)=>{
  const value=questions.get(id);
  if(value!==undefined){questions.delete(id);questions.set(id,value);}
  return value;
 };
 const pump=()=>{
  while(running<4&&queue.length){
   const run=queue.shift()!;running++;
   void run().finally(()=>{running--;pump();});
  }
 };
 return {
  catalog(){
   if(!catalogRequest)catalogRequest=readCatalog().catch(error=>{catalogRequest=undefined;throw error;});
   return catalogRequest;
  },
  peek,
  question(id:number):Promise<Question>{
   const value=peek(id);if(value!==undefined)return Promise.resolve(value);
   const existing=pending.get(id);if(existing)return existing;
   const request=new Promise<Question>((resolve,reject)=>{
    queue.push(async()=>{
     try{
      const question=await readQuestion(id);questions.set(id,question);
      // Keep at most eight preview pages; revisiting does not grow memory without limit.
      while(questions.size>128)questions.delete(questions.keys().next().value!);
      resolve(question);
     }catch(error){reject(error);}
     finally{pending.delete(id);}
    });
   });
   pending.set(id,request);pump();return request;
  }
 };
}
