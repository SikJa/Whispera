import {useEffect,useRef,useState,type PointerEvent,type RefObject} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {GripVertical,Minus,Plus,RotateCw,LocateFixed} from 'lucide-react';

export type DockEdge = 'bottom' | 'top' | 'left' | 'right';
type View={zoom:number;compact:boolean;horizontal?:boolean;edge?:DockEdge};
type Gesture={x:number;y:number;pending?:{x:number;y:number};ready:Promise<unknown>;running?:Promise<void>};
export function useCaptureDock(id:string,element:RefObject<HTMLElement|null>,onError:(error:string)=>void,beforeDrag?:()=>Promise<unknown>) {
  const [view,setView]=useState<View>({zoom:1,compact:false,horizontal:true,edge:'bottom'});
  // Hidden until the saved zoom/orientation is applied and the native window took its final size;
  // revealing earlier showed the dock growing and shrinking while it settled.
  const [settled,setSettled]=useState(false);
  const gesture=useRef<Gesture|undefined>(undefined);const live=useRef(true);
  const queue=useRef<Promise<unknown>>(Promise.resolve());
  const request=(action:string,args:Record<string,unknown>={})=>{
    const next=queue.current.catch(()=>{}).then(()=>invoke<View>('screen_overlay_customize',{id,action,...args}));
    queue.current=next;return next;
  };
  const applyView=(value?:View)=>{if(live.current&&value)setView(prev=>prev.zoom===value.zoom&&prev.compact===value.compact&&prev.horizontal===value.horizontal&&prev.edge===value.edge?prev:value);};
  const change=async(values:Partial<View>)=>{try{const value=await request('configure',values);applyView(value);}catch(e){onError(String(e));}};
  useEffect(()=>{
    live.current=true;setSettled(false);
    const reveal=()=>{if(live.current)setSettled(true);};
    const fallback=setTimeout(reveal,400);
    const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
    void request('get').then(async value=>{
      if(!live.current)return;
      applyView(value);
      await frame();await frame();
      const target=element.current,zoom=value?.zoom??1;
      if(live.current&&target&&target.offsetWidth>=32&&target.offsetHeight>=24)await request('size',{width:target.offsetWidth+8/zoom,height:target.offsetHeight+8/zoom});
    }).catch(e=>onError(String(e))).finally(()=>{clearTimeout(fallback);reveal();});
    return()=>{live.current=false;clearTimeout(fallback);};
  },[id]);
  useEffect(()=>{
    const target=element.current;if(!target)return;
    let timer:ReturnType<typeof setTimeout>|undefined,previous='',stopped=false;
    const measure=()=>{
      if(target.offsetWidth<32||target.offsetHeight<24)return;
      const width=target.offsetWidth+8/view.zoom,height=target.offsetHeight+8/view.zoom,key=`${width}:${height}:${view.zoom}`;
      if(key===previous)return;previous=key;
      if(!stopped)void request('size',{width,height}).catch(e=>onError(String(e)));
    };
    const observer=new ResizeObserver(()=>{clearTimeout(timer);timer=setTimeout(measure,24);});
    observer.observe(target);measure();return()=>{stopped=true;observer.disconnect();clearTimeout(timer);};
  },[id,view.zoom,view.compact,view.horizontal,view.edge,element]);
  const flush=(g:Gesture):Promise<void>=>{
    if(g.running)return g.running;
    const run=async()=>{await g.ready;while(g.pending){const point=g.pending;g.pending=undefined;await request('move',point);}};
    g.running=run().finally(()=>{g.running=undefined;});return g.running;
  };
  const start=(e:PointerEvent<HTMLButtonElement>)=>{
    if(e.button!==0||gesture.current)return;e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    const ready=(async()=>{await beforeDrag?.();await request('begin');})();
    gesture.current={x:e.screenX,y:e.screenY,ready};
    void ready.catch(e=>onError(String(e)));
  };
  const move=(e:PointerEvent<HTMLButtonElement>)=>{const g=gesture.current;if(!g)return;g.pending={x:e.screenX-g.x,y:e.screenY-g.y};void flush(g).catch(e=>onError(String(e)));};
  const finish=async(cancel=false)=>{const g=gesture.current;if(!g)return;gesture.current=undefined;try{await flush(g);const value=await request(cancel?'cancel':'end');applyView(value);}catch(e){onError(String(e));}};
  const grip=(label:string)=><button className="capture-dock-grip" aria-label={`Mover ${label}`} title="Arrastrá a cualquier borde para adaptar · Doble clic para restablecer" onPointerDown={start} onPointerMove={move} onPointerUp={()=>void finish()} onPointerCancel={()=>void finish(true)} onLostPointerCapture={()=>void finish()} onDoubleClick={()=>void request('reset').then(applyView).catch(e=>onError(String(e)))} onKeyDown={e=>{const delta=({ArrowLeft:[-10,0],ArrowRight:[10,0],ArrowUp:[0,-10],ArrowDown:[0,10]} as Record<string,number[]>)[e.key];if(delta){e.preventDefault();void request('nudge',{x:delta[0],y:delta[1]}).then(applyView).catch(e=>onError(String(e)));}}}><GripVertical size={15}/></button>;
  const sizing=(label:string)=><span className="capture-dock-sizing" aria-label={`Tamaño de ${label}`}><button aria-label={`Reducir ${label}`} title={`Reducir (${Math.round(view.zoom*100)} %)`} disabled={view.zoom<=.75} onClick={()=>void change({zoom:Math.max(.75,Math.round((view.zoom-.1)*100)/100)})}><Minus size={13}/></button><button aria-label={`Ampliar ${label}`} title={`Ampliar (${Math.round(view.zoom*100)} %)`} disabled={view.zoom>=1.5} onClick={()=>void change({zoom:Math.min(1.5,Math.round((view.zoom+.1)*100)/100)})}><Plus size={13}/></button></span>;
  const rotate=()=> <button aria-label={view.horizontal?'Orientar herramientas verticalmente':'Orientar herramientas horizontalmente'} title={view.horizontal?'Barra vertical':'Barra horizontal'} onClick={()=>void (async()=>{await beforeDrag?.();await change({horizontal:!view.horizontal});})()}><RotateCw size={15}/></button>;
  const resetPosition=()=>void (async()=>{await beforeDrag?.();const value=await request('reset');applyView(value);})().catch(e=>onError(String(e)));
  const reset=()=> <button aria-label="Restablecer posición de herramientas" title="Restablecer posición" onClick={resetPosition}><LocateFixed size={15}/></button>;
  return {...view,settled,change,grip,sizing,rotate,reset,resetPosition};
}
