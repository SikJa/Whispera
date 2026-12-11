import {useRef,useState,type CSSProperties} from 'react';
import {ImagePlus} from 'lucide-react';
import {invoke} from '@tauri-apps/api/core';
import PalettePanel from './PalettePanel';
import {selectionFromHex,selectionHex} from './palette';
import {appThemeFor,appThemes,BUNDLED_WALLPAPER} from './app-theme-data';
import {native} from './client';
export {appThemes,customAppTheme,applyAppTheme} from './app-theme-data';

async function scaledImage(file:File) {
  if(file.size>25*1024*1024)throw Error('Elegí una imagen de hasta 25 MB.');
  const image=await createImageBitmap(file);
  try{
    const factor=Math.min(1,1920/image.width,1200/image.height);
    const canvas=document.createElement('canvas');
    canvas.width=Math.max(1,Math.round(image.width*factor));
    canvas.height=Math.max(1,Math.round(image.height*factor));
    const context=canvas.getContext('2d',{alpha:false});
    if(!context)throw Error('No se pudo preparar la imagen.');
    context.drawImage(image,0,0,canvas.width,canvas.height);
    return await new Promise<Blob>((resolve,reject)=>canvas.toBlob(
      blob=>blob?resolve(blob):reject(Error('No se pudo guardar la imagen.')),native?'image/png':'image/webp',.85));
  }finally{image.close();}
}

export function AppThemePicker({value,background,image,dim,onChange,onBackgroundChange,onImageChange,onDimChange}:{
  value?:string;background?:string;image?:string;dim?:number;onChange:(value:string)=>void;
  onBackgroundChange:(value:string)=>void;onImageChange:(value:string)=>void;onDimChange:(value:number)=>void;
}) {
  const input=useRef<HTMLInputElement>(null);
  const [loading,setLoading]=useState(false);
  const [error,setError]=useState('');
  async function choose(file:File){
    setError('');setLoading(true);
    try{
      const blob=await scaledImage(file);
      if(native)onImageChange(await invoke<string>('settings_wallpaper_store',await blob.arrayBuffer()));
      else onImageChange(await new Promise<string>((resolve,reject)=>{
        const reader=new FileReader();
        reader.onload=()=>resolve(String(reader.result));reader.onerror=()=>reject(reader.error);
        reader.readAsDataURL(blob);
      }));
    }catch(cause){setError(cause instanceof Error?cause.message:String(cause));}
    finally{setLoading(false);}
  }
  const theme=appThemeFor(value);
  return <fieldset className="app-theme-picker"><legend>Tema de la aplicación</legend><p>Fondos, textos y acentos coordinados. Se guarda automáticamente.</p><div className="app-theme-options">
    {appThemes.map(option=><button key={option.id} type="button" aria-pressed={theme.id===option.id} onClick={()=>onChange(option.id)} style={{'--theme-surface':option.surface,'--theme-accent':option.accent} as CSSProperties}><span className="app-theme-swatch" aria-hidden="true"><i/><i/><i/></span><span>{option.name}</span></button>)}
  </div><div className="app-background-picker"><div><span>Fondo personalizado</span><p>Usá un color o una imagen para esta ventana.</p></div><div className="app-background-controls">
    <PalettePanel label="Elegir color de fondo" title="Color de fondo de la aplicación" value={selectionFromHex(background||theme.background)} onChange={selection=>onBackgroundChange(selectionHex(selection))}/>
    <input ref={input} type="file" accept="image/png,image/jpeg,image/webp,image/bmp" hidden onChange={event=>{const file=event.currentTarget.files?.[0];event.currentTarget.value='';if(file)void choose(file);}}/>
    <button className="app-wallpaper-pick" type="button" disabled={loading} onClick={()=>input.current?.click()}><ImagePlus size={16}/>{loading?'Preparando imagen…':image?'Cambiar imagen':'Elegir imagen de fondo'}</button>
    {image?<button type="button" disabled={loading} onClick={()=>{setError('');onImageChange('');}}>Quitar imagen</button>:<button className="app-background-reset" type="button" disabled={!background} onClick={()=>onBackgroundChange('')}>Usar fondo del tema</button>}
    {image!==BUNDLED_WALLPAPER&&<button type="button" disabled={loading} onClick={()=>{setError('');onImageChange(BUNDLED_WALLPAPER);}}>Usar imagen predeterminada</button>}
  </div></div>
  {image&&<div className="app-wallpaper-dim"><label htmlFor="wallpaper-dim">Oscurecer imagen</label><input id="wallpaper-dim" type="range" min={70} max={92} value={dim??74} onChange={event=>onDimChange(Number(event.target.value))}/><output htmlFor="wallpaper-dim">{dim??74}%</output></div>}
  {error&&<p role="alert" className="notice">{error}</p>}
  </fieldset>;
}
