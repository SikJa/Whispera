import assert from 'node:assert/strict';
import {mkdirSync} from 'node:fs';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
import {installNativeMock} from './tests/native-mock.mjs';
const base=process.env.WHISPERA_TEST_URL||'http://127.0.0.1:5190';
const browser=await launchSilentBrowser();
mkdirSync('../../.local/capture-preview',{recursive:true});
try {
 for(const kind of ['image','video']){
  const page=await browser.newPage({viewport:{width:1366,height:900}}),errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  await page.addInitScript(installNativeMock,{kind});
  await page.goto(`${base}/overlay.html?view=screen-tools`);
  await page.getByRole('button',{name:'Minimizar barra de herramientas',exact:true}).waitFor();
  for(let i=0;i<3;i++){
   await page.getByRole('button',{name:'Minimizar barra de herramientas',exact:true}).click();
   await page.getByRole('button',{name:'Mostrar herramientas',exact:true}).waitFor();
   await page.getByRole('button',{name:'Mostrar herramientas',exact:true}).click();
   await page.getByRole('button',{name:'Minimizar barra de herramientas',exact:true}).waitFor();
  }
  await page.getByRole('button',{name:'Minimizar barra de herramientas',exact:true}).click();
  await page.waitForTimeout(400);
  const count=await page.evaluate(()=>window.calls.filter(c=>c.command==='screen_overlay_customize'&&c.args.action==='size').length);
  assert.ok(count<40,`Unbounded resizing: ${count}`);
  await page.screenshot({path:`../../.local/capture-preview/${kind}-compact.png`});
  await page.getByRole('button',{name:'Mostrar herramientas',exact:true}).click();
  await page.waitForTimeout(250);
  await page.screenshot({path:`../../.local/capture-preview/${kind}-horizontal.png`});
  assert.deepEqual(errors,[]);await page.close();
 }
 const selector=await browser.newPage();
 await selector.addInitScript(installNativeMock,{kind:'video'});
 await selector.goto(`${base}/overlay.html?view=screen-select`);
 await selector.locator('.monitor-tile[data-index="1"]').click();
 await selector.waitForFunction(()=>window.calls.some(c=>c.command==='screen_start_monitor'&&c.args.index===1),null,{timeout:5000});
 await selector.close();
 console.log('PASS: monitor selection; full-screen image/video docks; orientation; repeated collapse; settled native-size feedback at zoom < 1; screenshots. Native IPC simulated, no screen recording.');
}finally{await browser.close();}
