import assert from 'node:assert/strict';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
import {installNativeMock} from './tests/native-mock.mjs';
const browser=await launchSilentBrowser();
try {
  for(const kind of ['video','image']) {
    const page=await browser.newPage({viewport:{width:1100,height:780}}),errors=[];
    page.on('pageerror',e=>errors.push(e.message));
    await page.addInitScript(installNativeMock,{kind});
    await page.goto(`${process.env.WHISPERA_TEST_URL||'http://127.0.0.1:5190'}/overlay.html?view=screen-tools`);
    const grip=page.getByRole('button',{name:'Mover herramientas',exact:true});await grip.waitFor();
    const b=await grip.boundingBox();
    await page.mouse.move(b.x+b.width/2,b.y+b.height/2);await page.mouse.down();
    await page.mouse.move(b.x+b.width/2+140,b.y+b.height/2+70,{steps:5});await page.mouse.up();
    await page.waitForFunction(()=>window.calls.some(c=>c.command==='screen_overlay_customize'&&c.args.action==='end'));
    const moves=await page.evaluate(()=>window.calls.filter(c=>c.command==='screen_overlay_customize'&&c.args.action==='move'));
    assert.ok(moves.length>0);assert.equal(moves.at(-1).args.x,140);assert.equal(moves.at(-1).args.y,70);
    await page.getByRole('button',{name:'Minimizar barra de herramientas',exact:true}).click();
    await page.getByRole('button',{name:'Mostrar herramientas',exact:true}).waitFor();
    await page.getByRole('button',{name:'Mover barra minimizada',exact:true}).waitFor();
    if(kind==='video')assert.equal(await page.getByRole('button',{name:'Detener video'}).count(),1);
    if(kind==='image')assert.equal(await page.getByRole('button',{name:'Copiar',exact:true}).count(),1);
    await page.getByRole('button',{name:'Mostrar herramientas',exact:true}).click();
    await page.getByRole('button',{name:'Minimizar barra de herramientas',exact:true}).waitFor();
    const surface=page.locator('.arch-dock');
    const box=await surface.boundingBox();assert.ok(box.x>=0&&box.y>=0&&box.x+box.width<=1100&&box.y+box.height<=780);
    const measured=await page.evaluate(()=>window.calls.filter(c=>c.command==='screen_overlay_customize'&&c.args.action==='size').map(c=>c.args));
    assert.ok(measured.length>0&&measured.every(x=>Number.isFinite(x.width)&&Number.isFinite(x.height)));
    assert.deepEqual(errors,[]);await page.close();
  }
  console.log('PASS: independent dock dragging, collapse, scale, sizing and essential actions (mocked IPC).');
}finally{await browser.close();}
