import assert from 'node:assert/strict';
import {mkdirSync} from 'node:fs';
import {join} from 'node:path';
import {PNG} from 'pngjs';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
import {installNativeMock} from './tests/native-mock.mjs';

const base=process.env.WHISPERA_TEST_URL||'http://127.0.0.1:5190';
const destination=process.env.WHISPERA_UI_OUT;
const fixture=process.env.WHISPERA_WALLPAPER_FIXTURE;
const sample=new PNG({width:2100,height:1000});
sample.data.fill(180);
const source=fixture||{name:'qa.png',mimeType:'image/png',buffer:PNG.sync.write(sample)};
if(destination)mkdirSync(destination,{recursive:true});

const browser=await launchSilentBrowser();
try{
  const page=await browser.newPage({viewport:{width:1180,height:820},deviceScaleFactor:1,reducedMotion:'reduce'});
  const setup=()=>{
    const original=window.__TAURI_INTERNALS__.invoke;
    const defaults={appTheme:'graphite',appBackground:'#000000',appBackgroundImage:'bundled',appBackgroundDim:74,color:'#000000'};
    let settings=JSON.parse(sessionStorage.getItem('qa-settings')||'null');
    let image=undefined;
    window.__TAURI_INTERNALS__.convertFileSrc=(id,protocol)=>protocol==='whispera-wallpaper'?image:id;
    window.__TAURI_INTERNALS__.invoke=async(command,args,options)=>{
      if(command==='settings_wallpaper_store'){
        const blob=new Blob([args],{type:'image/png'});
        image=URL.createObjectURL(blob);
        const data=new DataView(args);
        window.qaImageSize=[data.getUint32(16),data.getUint32(20)];
        return '81818181-8181-4181-8181-818181818181';
      }
      if(command==='plugin:dialog|open')return 'C:\\Pruebas\\Mesa de trabajo.mp4';
      if(command==='save_settings'){
        settings=args.settings;sessionStorage.setItem('qa-settings',JSON.stringify(settings));return;
      }
      const result=await original(command,args,options);
      if(command==='read_settings')return {...result,...defaults,...settings};
      if(command==='snapshot')return {...result,settings:{...result.settings,model:'whisper-large-v3-turbo',placement:'right',pattern:'wave',...defaults,...settings}};
      return result;
    };
  };
  await page.addInitScript({content:`(${installNativeMock})();(${setup})();`});
  await page.goto(base+'/?view=settings');
  await page.getByRole('heading',{name:'Transcripción',exact:true}).waitFor();
  const wallpaper=page.locator('.settings-wallpaper img');
  await wallpaper.evaluate(img=>img.decode());
  assert.match(await wallpaper.getAttribute('src'),/wallpaper-default.*\.webp$/);
  const background=()=>page.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue('--app-background').trim());
  assert.equal(await background(),'#000000');
  const sidebar=page.locator('.settings-sidebar');
  const fold=sidebar.getByRole('button',{name:'Contraer sidebar'});
  assert.equal(await fold.evaluate(button=>button.parentElement.querySelector('.desktop-brand strong').textContent),'Whispera');
  await fold.click();
  await sidebar.getByRole('button',{name:'Expandir sidebar'}).click();
  await fold.waitFor();
  await page.getByRole('button',{name:'Apariencia',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.color-values code')?.textContent==='#000000');
  await page.locator('input[type=file][accept*="image/png"]').setInputFiles(source);
  await page.locator('.settings-wallpaper img[src^="blob:"]').waitFor();
  await wallpaper.evaluate(img=>img.decode());
  const [width,height]=await page.evaluate(()=>window.qaImageSize);
  assert.ok(width<=1920&&height<=1200,'the copy uploaded to Rust is already bounded');
  await page.locator('#wallpaper-dim').fill('78');
  await page.waitForFunction(()=>JSON.parse(sessionStorage.getItem('qa-settings')||'{}').appBackgroundDim===78);
  assert.equal(await page.evaluate(()=>JSON.parse(sessionStorage.getItem('qa-settings')).appBackgroundImage),'81818181-8181-4181-8181-818181818181');
  if(destination){
    await page.evaluate(()=>document.fonts.ready);
    await page.screenshot({path:join(destination,'fondo-con-imagen.png'),animations:'disabled'});
    await sidebar.screenshot({path:join(destination,'boton-sidebar.png'),animations:'disabled'});
  }
  await page.getByRole('button',{name:'Convertir archivo',exact:true}).click();
  await page.getByRole('button',{name:'Elegir archivo',exact:true}).click();
  const format=page.locator('#convert-format');
  await format.focus();
  await format.press('ArrowDown');
  const list=page.getByRole('listbox');
  await list.getByRole('group',{name:'Video',exact:true}).waitFor();
  await list.getByRole('group',{name:'Audio',exact:true}).waitFor();
  if(destination)await page.screenshot({path:join(destination,'selector-formato-abierto.png'),animations:'disabled'});
  await page.keyboard.press('Escape');
  await list.waitFor({state:'hidden'});
  await page.waitForFunction(()=>document.activeElement?.id==='convert-format');
  await format.press('ArrowDown');
  await list.getByRole('option',{name:'MP4',exact:true}).click();
  assert.equal(await format.getAttribute('data-value'),'mp4');
  await page.getByRole('button',{name:'Apariencia',exact:true}).click();
  await page.getByRole('button',{name:'Quitar imagen',exact:true}).click();
  await wallpaper.waitFor({state:'detached'});
  assert.equal(await background(),'#000000');
  await page.waitForFunction(()=>JSON.parse(sessionStorage.getItem('qa-settings')||'{}').appBackgroundImage==='');
  await page.reload();
  await page.getByRole('button',{name:'Apariencia',exact:true}).click();
  assert.equal(await wallpaper.count(),0);
  await page.getByRole('button',{name:'Usar imagen predeterminada',exact:true}).click();
  await wallpaper.evaluate(img=>img.decode());
  await page.waitForFunction(()=>JSON.parse(sessionStorage.getItem('qa-settings')||'{}').appBackgroundImage==='bundled');
  console.log('PASS: bundled wallpaper and black defaults, removal and restoration, bounded upload, saved opacity, sidebar toggle and accessible grouped format menu.');
}finally{await browser.close();}
