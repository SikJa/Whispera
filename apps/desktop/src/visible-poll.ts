
// Keep native background work running; suspend only hidden UI status requests.
// `interval` may be a function so callers can poll fast only while something is happening.
// The returned stop function also exposes `kick()` to run now and reschedule (e.g. on a push event).
export function visiblePoll(task:()=>Promise<void>,interval:number|(()=>number)){
 let stopped=false,pending=false,again=false;
 let timer:ReturnType<typeof setTimeout>|undefined;
 const delay=()=>typeof interval==='function'?interval():interval;
 const run=async()=>{
  clearTimeout(timer);
  if(stopped||document.hidden)return;
  if(pending){again=true;return;}
  pending=true;
  try{await task();}
  finally{
   pending=false;
   if(!stopped&&!document.hidden){if(again){again=false;void run();}else timer=setTimeout(run,delay());}
  }
 };
 const visibility=()=>{if(document.hidden){clearTimeout(timer);again=false;}else void run();};
 const focus=()=>void run();
 document.addEventListener('visibilitychange',visibility);window.addEventListener('focus',focus);void run();
 const stop=()=>{stopped=true;clearTimeout(timer);document.removeEventListener('visibilitychange',visibility);window.removeEventListener('focus',focus);};
 return Object.assign(stop,{kick:()=>void run()});
}
