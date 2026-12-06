import assert from 'node:assert/strict';
import {createServer} from 'vite';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
import {installNativeMock} from './tests/native-mock.mjs';
const server=process.env.WHISPERA_TEST_URL?null:await createServer({server:{host:'127.0.0.1',port:0}});await server?.listen();
const base=process.env.WHISPERA_TEST_URL||`http://127.0.0.1:${server.httpServer.address().port}`;
const browser=await launchSilentBrowser();
async function fitNativeHost(page){
  await page.waitForFunction(()=>window.calls.some(c=>c.command==='screen_overlay_customize'&&c.args.action==='size'));
  await page.evaluate(()=>document.fonts.ready);
  for(let attempt=0;attempt<6;attempt++){
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
    const size=await page.evaluate(()=>window.calls.findLast(c=>c.command==='screen_overlay_customize'&&c.args.action==='size').args);
    const target={width:Math.ceil(size.width),height:Math.ceil(size.height)};
    if(target.width===page.viewportSize().width&&target.height===page.viewportSize().height)return;
    await page.setViewportSize(target);
  }
  assert.fail('The dock size must converge after fonts and native resizing');
}
try{
  const page=await browser.newPage({viewport:{width:640,height:480}}),errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  await page.addInitScript(installNativeMock,{kind:'video'});
  await page.goto(base + '/overlay.html?view=screen-select');
  await page.locator('.screen-selection').waitFor();
  await page.mouse.move(100,100);await page.mouse.down();await page.mouse.move(500,300);
  assert.equal(await page.locator('.screen-selection-rect span').count(),0,'selection must not show pixel dimensions');
  await page.mouse.up();
  // The native observer grows the dock to include its new movement/size controls.
  await page.setViewportSize({width:640,height:140});
  await page.goto(base + '/overlay.html?view=screen-tools');
  await page.evaluate(()=>{window.videoStatus={phase:'recording',seconds:123,path:'',error:''};});
  const camera=page.getByRole('button',{name:'Capturar imagen del video'});
  await camera.waitFor();await fitNativeHost(page);await camera.click();
  await page.waitForFunction(()=>window.calls.some(c=>c.command==='screen_video_snapshot'));
  assert.deepEqual(await page.evaluate(()=>window.calls.find(c=>c.command==='screen_video_snapshot').args),{id:'test-session'});
  assert.equal(await page.evaluate(()=>window.videoStatus.phase),'recording');
  const bar=await page.locator('.arch-dock').boundingBox();
  for(const name of ['Capturar imagen del video','Pausar video','Detener video','Regrabar video','Cancelar video']){
    const box=await page.getByRole('button',{name}).boundingBox();
    assert.ok(box.x>=bar.x&&box.x+box.width<=bar.x+bar.width&&box.y>=bar.y&&box.y+box.height<=bar.y+bar.height&&box.y+box.height<=page.viewportSize().height,`${name} fits without clipping: ${JSON.stringify({box,bar})}`);
  }
  await page.getByRole('button',{name:'Pausar video'}).click();
  await page.waitForFunction(()=>window.videoStatus.phase==='paused');
  await camera.click();assert.equal(await page.evaluate(()=>window.videoStatus.phase),'paused');
  await page.screenshot({path:'../../.local/capture-controls-headless.png'});
  const image=await browser.newPage({viewport:{width:640,height:140}});
  await image.addInitScript(installNativeMock,{kind:'image',windowLabel:'image-tools'});
  // Exercise the extra native resize caused by a font arriving after first paint.
  await image.route('**/*.woff2',async route=>{await new Promise(resolve=>setTimeout(resolve,150));await route.continue();});
  await image.goto(base+'/overlay.html?view=screen-tools');
  const copy=image.getByRole('button',{name:'Copiar',exact:true});await copy.waitFor();await fitNativeHost(image);
  const styles=await copy.evaluate(button=>({width:button.clientWidth,scroll:button.scrollWidth}));
  assert.ok(styles.width>=70&&styles.scroll<=styles.width,'Copy text fits entirely');
  const actions=await image.locator('.arch-dock').boundingBox();
  for(const button of await image.locator('.arch-dock button').all()){
    const box=await button.boundingBox();assert.ok(box.x>=actions.x&&box.x+box.width<=actions.x+actions.width&&box.y>=actions.y&&box.y+box.height<=actions.y+actions.height&&box.y+box.height<=image.viewportSize().height,`Image actions fit native host: ${JSON.stringify({label:await button.getAttribute('aria-label'),box,actions,host:image.viewportSize()})}`);
  }
  await copy.click();await image.waitForFunction(()=>window.calls.some(call=>call.command==='screen_editor_action'&&call.args.action.action==='copy'));
  await image.close();
  assert.deepEqual(errors,[]);
  console.log('PASS headless: unified ArchDock video/image controls fit without clipping and preserve recording/paused state. IPC mocked.');
}finally{await browser.close();await server?.close();}
