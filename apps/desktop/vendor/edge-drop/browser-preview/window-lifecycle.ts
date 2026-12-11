type Rect = { x:number; y:number; width:number; height:number };
type Invoke = (command:string,args:Record<string,unknown>)=>Promise<unknown>;

// Visibility follows explicit panel state, never the presence of hidden DOM nodes.
export function libraryWindow(invoke:Invoke, rectangles:()=>Rect[], beforeShow:()=>Promise<boolean>=async()=>true) {
  let wanted=false, shown=false, busy=false, revision=0, signature='';
  let generation:number|undefined;
  const close=async()=>{
    wanted=false;shown=false;signature='';++revision;
    await invoke('library_window',{operation:'hide',generation});
  };
  const sync=async()=>{
    if(!wanted||busy)return;
    const rects=rectangles();
    if(!rects.length){if(shown)await close();return;}
    const next=JSON.stringify(rects);
    if(shown&&signature===next)return;
    const current=revision, requestGeneration=generation;
    busy=true;
    try{
      const painted=shown?true:await beforeShow();
      if(!wanted||current!==revision)return;
      const latest=shown?rects:rectangles();
      if(!latest.length)return;
      await invoke('recorder_region',{rects:latest});
      if(!wanted||current!==revision)return;
      if(!shown){
        const accepted=await invoke('library_window',{operation:'show',generation:requestGeneration,painted});
        if(accepted===false)return;
        if(!wanted||current!==revision){
          if(!wanted)await invoke('library_window',{operation:'hide',generation:requestGeneration});
          return;
        }
        shown=true;
      }
      signature=JSON.stringify(latest);
    }catch(error){
      if(current===revision){await close();}
      throw error;
    }finally{
      busy=false;
      if(wanted&&current!==revision)await sync();
    }
  };
  // Native code can hide the window (captures, Configuración) without this module
  // seeing it; every open must request show again or the panel stays invisible.
  return {close,sync,open:(requestGeneration?:number)=>{
    if(wanted&&requestGeneration!==undefined&&generation===requestGeneration)return sync();
    generation=requestGeneration;wanted=true;shown=false;signature='';++revision;return sync();
  }};
}
