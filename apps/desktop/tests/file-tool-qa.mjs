import {join} from 'node:path';

export async function captureFileTool(page, directory, name) {
  if (!directory) return;
  await page.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.querySelectorAll('.desktop-brand img')].map(img => img.decode()));
  });
  await page.locator('.settings-sidebar[data-filled="true"]').waitFor();
  await page.waitForFunction(() => {
    const sidebar = document.querySelector('.settings-sidebar');
    const tool = [...document.querySelectorAll('.file-tool')].find(node => node.getClientRects().length);
    const active = sidebar?.querySelector('.sidebar-active-surface');
    if (!sidebar || !tool || !active || getComputedStyle(active).transform !== 'none') return false;
    const opaque = [...sidebar.children, active].every(node => Number(getComputedStyle(node).opacity) >= .999);
    return opaque && [sidebar, tool].every(root => root.getAnimations({subtree:true}).every(animation =>
      !Number.isFinite(animation.effect?.getComputedTiming().endTime) ||
      (!animation.pending && animation.playState !== 'running'),
    ));
  }, undefined, {timeout:10000});
  await page.screenshot({path:join(directory,name + '.png')});
}

export async function dragMedia(page, workspace, event, paths, inside = true) {
  const bounds = await workspace.boundingBox();
  await page.evaluate(({event,paths,inside,bounds}) => {
    const x = inside ? bounds.x + bounds.width / 2 : 8;
    const y = bounds.y + Math.min(75, bounds.height / 2);
    window.emitNative('tauri://drag-' + event,{paths,position:{x:x * devicePixelRatio,y:y * devicePixelRatio}});
  },{event,paths,inside,bounds});
}
