import {useEffect, useSyncExternalStore} from 'react';
import {CheckCheck, X} from 'lucide-react';

type Notice = {text:string; error:boolean};

export function createNoticeStore(restored:boolean) {
  let queue:Notice[] = restored ? [{text:'备份恢复完成', error:false}] : [];
  const listeners=new Set<()=>void>();
  const notify=()=>{for(const listener of listeners)listener();};
  return {
    subscribe(listener:()=>void) {
      listeners.add(listener);
      return ()=>{listeners.delete(listener);};
    },
    current:()=>queue[0],
    toast(text:string,error=false) {
      if(error && queue.some(item=>item.error && item.text===text))return;
      queue=[...queue.filter(item=>item.error),{text,error}];
      notify();
    },
    dismiss(notice:Notice) {
      if(queue[0]!==notice)return;
      queue=queue.slice(1);
      notify();
    },
  };
}

export function NoticeBanner({store}:{store:ReturnType<typeof createNoticeStore>}) {
  const notice=useSyncExternalStore(store.subscribe,store.current);
  useEffect(()=>{
    if(!notice||notice.error)return;
    const timer=setTimeout(()=>store.dismiss(notice),5000);
    return ()=>clearTimeout(timer);
  },[store,notice]);
  if(!notice)return null;
  return <div role={notice.error?'alert':'status'} className={notice.error?'toast error':'toast'}>
    {notice.error?<X size={17}/>:<CheckCheck size={18}/>}<span>{notice.text}</span>
    <button onClick={()=>store.dismiss(notice)} aria-label="关闭提示"><X size={15}/></button>
  </div>;
}
