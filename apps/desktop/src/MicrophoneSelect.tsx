import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { native } from "./client";
import WhisperaSelect from './WhisperaSelect';

// Devices are re-read on focus so a headset plugged in later appears without reopening.
export function MicrophoneSelect({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const [devices, setDevices] = useState<string[]>([]);
  const load = () => { if (native) void invoke<string[]>("audio_input_devices").then(list => setDevices(Array.isArray(list) ? list : [])).catch(() => setDevices([])); };
  useEffect(load, []);
  const missing = Boolean(value) && devices.length > 0 && !devices.includes(value);
  return <div className="form-row">
    <label htmlFor="microphone">Micrófono<span>{missing ? "No está conectado: se usa el predeterminado." : "Se usa al dictar."}</span></label>
    <WhisperaSelect id="microphone" label="Micrófono" value={value} onFocus={load} onChange={onChange}
      options={[{value:'',label:'Predeterminado del sistema'},...(value&&!devices.includes(value)?[{value,label:value}]:[]),...devices.map(device=>({value:device,label:device}))]}/>
  </div>;
}
