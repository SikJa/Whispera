import assert from 'node:assert/strict';
import {createServer} from 'vite';
import {launchSilentBrowser} from './tests/silent-browser.mjs';
const server = process.env.WHISPERA_TEST_URL ? null : await createServer({server:{host:'127.0.0.1',port:0}});
await server?.listen();
const browser = await launchSilentBrowser();
try {
  const page = await browser.newPage();
  await page.addInitScript(() => {
    window.samples = [];
    const original = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function(...args) {
      window.samples.push(this);
      return original.apply(this, args);
    };
  });
  await page.goto(process.env.WHISPERA_TEST_URL || `http://127.0.0.1:${server.httpServer.address().port}`);
  await page.getByRole('button',{name:'Sonidos',exact:true}).click();
  await page.getByRole('radio',{name:/Gota/}).click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('whispera-v2-preview') || '{}').settings?.soundTheme === 'gota');
  await page.getByRole('button',{name:'Escuchar inicio de Gota',exact:true}).click();
  assert.equal(await page.evaluate(() => new URL(window.samples.at(-1).src).pathname), '/sound-lab/gota-start.wav');
  await page.getByRole('button',{name:'Escuchar fin de Gota',exact:true}).click();
  assert.equal(await page.evaluate(() => new URL(window.samples.at(-1).src).pathname), '/sound-lab/gota-stop.wav');
  assert.equal(await page.evaluate(() => window.samples.at(-2).paused), true, 'manual previews must not overlap');
  await page.getByRole('radio',{name:/Seda/}).click();
  await page.getByRole('button',{name:'Escuchar inicio de Seda',exact:true}).click();
  await page.getByRole('button',{name:'Transcripción',exact:true}).click();
  const count = await page.evaluate(() => window.samples.length);
  await page.waitForTimeout(800);
  assert.equal(await page.evaluate(() => window.samples.length), count, 'leaving sounds cancels delayed playback');
  assert.equal(await page.evaluate(() => window.samples.every(s=>s.paused)), true);
  await page.getByRole('button',{name:'Sonidos',exact:true}).click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('whispera-v2-preview') || '{}').settings?.soundTheme === 'seda');
  await page.reload();
  await page.getByRole('button',{name:'Sonidos',exact:true}).click();
  assert.equal(await page.getByRole('radio',{name:/Seda/}).getAttribute('aria-checked'), 'true');
  console.log('PASS: interactive sound cards, non-overlapping previews, automatic saving and cleanup.');
} finally { await browser.close(); await server?.close(); }
