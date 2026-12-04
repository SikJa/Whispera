import assert from 'node:assert/strict';
import {createServer} from 'vite';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
import {installNativeMock} from './tests/native-mock.mjs';
const server=process.env.WHISPERA_TEST_URL?null:await createServer({server:{host:'127.0.0.1',port:0}});
await server?.listen();
const base=process.env.WHISPERA_TEST_URL||`http://127.0.0.1:${server.httpServer.address().port}`;
const browser=await launchSilentBrowser();
try{
 const page=await browser.newPage({viewport:{width:1100,height:850}}),errors=[];
 page.on('pageerror',e=>errors.push(e.message));
 await page.addInitScript(installNativeMock,{});
 await page.addInitScript(()=>{
  const original=window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke=async(command,args)=>{
   if(command==='screen_pending')return window.discarded?[]:[{id:'test-pending',error:'Encoder agotado',bytes:5242880,modified:1796000000}];
   if(command==='screen_pending_discard'){window.calls.push({command,args});window.discarded=true;return null;}
   return original(command,args);
  };
 });
 for(let pass=0;pass<2;pass++){
  await page.goto(base+'/');
  await page.getByRole('button',{name:'Capturas y video',exact:true}).click();
  const pending=page.getByRole('region',{name:'Videos pendientes de recuperación'});
  await pending.waitFor();
  await pending.getByRole('button',{name:'Ver originales',exact:true}).click();
  assert.ok(await page.evaluate(()=>window.calls.some(c=>c.command==='screen_pending_reveal'&&c.args.id==='test-pending')));
  assert.match(await pending.innerText(),/5\.0 MB/);
  assert.doesNotMatch(await pending.innerText(),/[A-Z]:\\/,'no folder paths in the list');
 }
 const pending=page.getByRole('region',{name:'Videos pendientes de recuperación'});
 await pending.getByRole('button',{name:'Descartar',exact:true}).click();
 assert.ok(!await page.evaluate(()=>window.calls.some(c=>c.command==='screen_pending_discard')),'discarding asks first');
 await pending.getByRole('button',{name:'Borrar originales',exact:true}).click();
 await pending.waitFor({state:'detached'});
 assert.ok(await page.evaluate(()=>window.calls.some(c=>c.command==='screen_pending_discard'&&c.args.id==='test-pending')));
 assert.deepEqual(errors,[]);
 console.log('PASS: failed video remains discoverable after reload, with original-file and confirmed discard actions. Silent headless; native IPC mocked.');
}finally{await browser.close();await server?.close();}
