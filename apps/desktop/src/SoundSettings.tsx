import { useEffect, useRef, useState } from 'react';
import { Check, Play } from 'lucide-react';
import { SettingsSwitch } from './ResourceControls';
import { soundPairs } from './SoundLab';
import type { Settings } from './client';

export default function SoundSettings({ settings, patch, onError }: {
  settings: Settings;
  patch: (change: Partial<Settings>) => void;
  onError: (message: string) => void;
}) {
  const audio = useRef<HTMLAudioElement | null>(null);
  const timers = useRef<ReturnType<typeof setTimeout>[]>([]);
  const generation = useRef(0);
  const [playing, setPlaying] = useState<string>('');

  function stop() {
    generation.current++;
    timers.current.forEach(clearTimeout);
    timers.current = [];
    audio.current?.pause();
    audio.current = null;
    setPlaying('');
  }
  useEffect(() => stop, []);

  function preview(theme: string, cue: 'start' | 'stop') {
    stop();
    const token = generation.current;
    setPlaying(`${theme}:${cue}`);
    const sample = new Audio(`/sound-lab/${theme}-${cue}.wav`);
    sample.volume = .35;
    audio.current = sample;
    sample.onended = () => {
      if (generation.current === token) setPlaying('');
    };
    void sample.play().then(() => {
      if (generation.current !== token) sample.pause();
    }).catch(() => {
      if (generation.current === token) {
        setPlaying('');
        onError('No se pudo reproducir la muestra de sonido.');
      }
    });
    timers.current.push(setTimeout(() => {
      if (generation.current === token) stop();
    }, 2000));
  }

  function selectTheme(id: string) {
    patch({ soundTheme: id });
    preview(id, 'start');
  }

  return (
    <>
      <div className="swift-group">
        <div className="form-row">
          <label htmlFor="sounds-on">
            Sonidos de grabación
            <span>Aviso sutil al iniciar y terminar cada dictado.</span>
          </label>
          <SettingsSwitch
            id="sounds-on"
            label="Activar sonidos"
            checked={settings.sounds}
            onChange={sounds => patch({ sounds })}
          />
        </div>
      </div>

      <h3>Tema de sonido</h3>
      <div
        className={`swift-group${settings.sounds ? '' : ' sound-list-muted'}`}
        role="radiogroup"
        aria-label="Tema de sonidos"
      >
        {soundPairs.map(pair => {
          const selected = settings.soundTheme === pair.id;
          return (
            <div className="sound-row" key={pair.id} data-selected={selected}>
              <button
                type="button"
                className="sound-row-pick"
                role="radio"
                aria-checked={selected}
                onClick={() => selectTheme(pair.id)}
              >
                <span className="sound-row-check" aria-hidden="true">
                  {selected && <Check size={15} strokeWidth={2.4} />}
                </span>
                <span>
                  <strong>{pair.name}</strong>
                  <small>{pair.note}</small>
                </span>
              </button>
              <div className="sound-row-actions">
                <button
                  type="button"
                  className="sound-cue-pill"
                  data-playing={playing === `${pair.id}:start`}
                  onClick={() => preview(pair.id, 'start')}
                  aria-label={`Escuchar inicio de ${pair.name}`}
                >
                  <Play size={10} fill="currentColor" />Inicio
                </button>
                <button
                  type="button"
                  className="sound-cue-pill"
                  data-playing={playing === `${pair.id}:stop`}
                  onClick={() => preview(pair.id, 'stop')}
                  aria-label={`Escuchar fin de ${pair.name}`}
                >
                  <Play size={10} fill="currentColor" />Fin
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
}
