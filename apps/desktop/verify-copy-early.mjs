import assert from 'node:assert/strict';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
import {installNativeMock} from './tests/native-mock.mjs';

const base=process.env.WHISPERA_TEST_URL||'http://127.0.0.1:5190';
const mock=`(${installNativeMock})({kind:'image',width:400,height:300});`;
const delayBackground=()=>{
  window.editorContext={...window.editorContext,rect:{x:40,y:30,width:400,height:300},
    monitor_width:640,monitor_height:480,source_label:'screen-select-0'};
  const original=window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke=async(command,args,options)=>{
    const result=await original(command,args,options);
    if(command==='screen_editor_background'&&!window.imageReleased){
      return new Promise(resolve=>{window.releaseImage=()=>{window.imageReleased=true;resolve(result);};});
    }
    return result;
  };
};
const relayToolbar=()=>{
  const original=window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke=async(command,args,options)=>{
    if(command==='screen_editor_action')await window.qaRelayToInk(args);
    return original(command,args,options);
  };
};

const browser=await launchSilentBrowser();
try {
  for(const route of ['Ctrl+C','Copiar']){
    const ink=await browser.newPage({viewport:{width:640,height:480}});
    await ink.addInitScript({content:`${mock}(${delayBackground})();`});
    await ink.goto(base+'/overlay.html?view=screen-ink');
    await ink.waitForFunction(()=>!!window.releaseImage&&window.calls.some(call=>
      call.command==='plugin:event|listen'&&call.args.event==='screen-editor-action'));
    if(route==='Ctrl+C'){
      await ink.keyboard.press('Control+c');
      await ink.keyboard.press('Control+c');
    }else{
      const tools=await browser.newPage({viewport:{width:420,height:480}});
      await tools.exposeFunction('qaRelayToInk',args=>ink.evaluate(payload=>window.emitNative('screen-editor-action',payload),args));
      await tools.addInitScript({content:`${mock}(${relayToolbar})();`});
      await tools.goto(base+'/overlay.html?view=screen-tools');
      const copy=tools.getByRole('button',{name:'Copiar',exact:true});
      await copy.click();
      await copy.click();
      await tools.waitForFunction(()=>window.calls.filter(call=>
        call.command==='screen_editor_action'&&call.args.id==='test-session'&&call.args.action.action==='copy').length===2);
      await tools.close();
    }
    await ink.waitForFunction(()=>window.exports.length===1,null,{timeout:5000});
    assert.equal(await ink.evaluate(()=>window.imageReleased===true),false,`${route} copies before the background loads`);
    await ink.evaluate(()=>window.releaseImage());
    await ink.waitForFunction(()=>document.querySelector('.screen-ink canvas')?.getContext('2d').getImageData(20,20,1,1).data[3]===255);
    assert.deepEqual(await ink.evaluate(()=>window.exports),[{id:'test-session',action:'copy',bytes:[]}],`${route} exports exactly once`);
    await ink.close();
  }
  console.log('PASS: Ctrl+C and the real Copiar button each export once before the background loads. IPC mocked.');
} finally { await browser.close(); }
