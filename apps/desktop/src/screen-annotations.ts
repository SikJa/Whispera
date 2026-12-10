export type Shape = 'rectangle' | 'ellipse' | 'triangle' | 'diamond' | 'hexagon' | 'star';
export type FontId = 'sans' | 'serif' | 'mono' | 'hand' | 'display';
export const TEXT_FONTS: readonly { id: FontId; label: string; family: string; weight: number }[] = [
  { id: 'sans', label: 'Sans', family: '"Instrument Sans Variable", "Segoe UI", sans-serif', weight: 600 },
  { id: 'serif', label: 'Serif', family: 'Georgia, "Times New Roman", serif', weight: 600 },
  { id: 'mono', label: 'Mono', family: '"Cascadia Code", Consolas, monospace', weight: 600 },
  { id: 'hand', label: 'Mano', family: '"Segoe Print", "Bradley Hand", cursive', weight: 600 },
  { id: 'display', label: 'Bold', family: 'Impact, "Arial Black", sans-serif', weight: 700 },
];
export const fontSpec = (id?: FontId) => TEXT_FONTS.find(f => f.id === id) ?? TEXT_FONTS[0];
export type Tool = 'pointer' | 'pen' | 'line' | 'arrow' | Shape | 'highlight' | 'text' | 'blur';
export const isShape = (tool: Tool): tool is Shape => ['rectangle','ellipse','triangle','diamond','hexagon','star'].includes(tool);
export type Point = { x: number; y: number };
export type Mark = { id: string; tool: Tool; color: string; width: number; font?: FontId; points: Point[]; text?: string; bitmap?: HTMLCanvasElement };
export type History = { past: Mark[][]; present: Mark[]; future: Mark[][] };
export const emptyHistory = (): History => ({ past: [], present: [], future: [] });
export function commit(history: History, marks: Mark[]): History {
  return { past: [...history.past.slice(-79), history.present], present: marks, future: [] };
}
export function undo(history: History): History {
  if (!history.past.length) return history;
  return { past: history.past.slice(0, -1), present: history.past.at(-1)!, future: [history.present, ...history.future] };
}
export function redo(history: History): History {
  if (!history.future.length) return history;
  return { past: [...history.past, history.present], present: history.future[0], future: history.future.slice(1) };
}
export function constrained(start: Point, end: Point, tool: Tool, shift: boolean): Point {
  if (!shift) return end;
  const dx = end.x - start.x, dy = end.y - start.y;
  if (isShape(tool) || tool === 'blur') {
    const size = Math.max(Math.abs(dx), Math.abs(dy));
    return { x: start.x + Math.sign(dx || 1) * size, y: start.y + Math.sign(dy || 1) * size };
  }
  if (tool === 'line' || tool === 'arrow') {
    const angle = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * Math.PI / 4;
    const length = Math.hypot(dx, dy);
    return { x: start.x + Math.cos(angle) * length, y: start.y + Math.sin(angle) * length };
  }
  return end;
}
export function bounds(mark: Mark) {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  const points = mark.points;
  for (let i = 0; i < points.length; i++) {
    const p = points[i];
    if (p.x < minX) minX = p.x;
    if (p.x > maxX) maxX = p.x;
    if (p.y < minY) minY = p.y;
    if (p.y > maxY) maxY = p.y;
  }
  return {
    x: minX,
    y: minY,
    width: mark.tool === 'text' ? Math.max(24, (mark.text?.length ?? 1) * (14 + mark.width * 3) * .62) : maxX - minX,
    height: mark.tool === 'text' ? 18 + mark.width * 3 : maxY - minY,
  };
}
export function hitTest(marks: Mark[], point: Point) {
  for (let i = marks.length - 1; i >= 0; i--) {
    const mark = marks[i];
    const b = bounds(mark), margin = Math.max(7, mark.width);
    if (point.x >= b.x - margin && point.x <= b.x + b.width + margin && point.y >= b.y - margin && point.y <= b.y + b.height + margin) {
      return mark;
    }
  }
  return undefined;
}
export function paint(ctx: CanvasRenderingContext2D, mark: Mark) {
  const first = mark.points[0], last = mark.points.at(-1)!;
  if (!first) return;
  ctx.save(); ctx.strokeStyle = mark.color; ctx.fillStyle = mark.color;
  ctx.lineWidth = mark.width; ctx.lineCap = 'round'; ctx.lineJoin = 'round';
  if (mark.tool === 'text') {
    const spec = fontSpec(mark.font);
    ctx.font = `${spec.weight} ${14 + mark.width * 3}px ${spec.family}`; ctx.textBaseline = 'top';
    ctx.fillText(mark.text ?? '', first.x, first.y);
  } else if (isShape(mark.tool) || mark.tool === 'blur') {
    const b = bounds(mark);
    if (mark.tool === 'blur' && mark.bitmap) {
      ctx.beginPath();ctx.roundRect(b.x,b.y,b.width,b.height,Math.min(12,b.width/4,b.height/4));ctx.clip();
      ctx.drawImage(mark.bitmap,b.x,b.y,b.width,b.height);
    }
    else if (mark.tool === 'rectangle' || mark.tool === 'blur') ctx.strokeRect(b.x, b.y, b.width, b.height);
    else {
      ctx.beginPath();
      if (mark.tool === 'ellipse') ctx.ellipse(b.x+b.width/2,b.y+b.height/2,b.width/2,b.height/2,0,0,Math.PI*2);
      else {
        const vertices = mark.tool === 'triangle' ? [[.5,0],[1,1],[0,1]] : mark.tool === 'diamond' ? [[.5,0],[1,.5],[.5,1],[0,.5]] : Array.from({length:mark.tool==='star'?10:6},(_,i)=>{
          const angle=i*Math.PI*2/(mark.tool==='star'?10:6)-Math.PI/2, radius=mark.tool==='star'&&i%2?.43:1;
          return [.5+Math.cos(angle)*.5*radius,.5+Math.sin(angle)*.5*radius];
        });
        vertices.forEach(([x,y],i)=>i?ctx.lineTo(b.x+x*b.width,b.y+y*b.height):ctx.moveTo(b.x+x*b.width,b.y+y*b.height));ctx.closePath();
      }
      ctx.stroke();
    }
  } else {
    if (mark.tool === 'highlight') { ctx.globalAlpha = .35; ctx.lineWidth = mark.width * 6; ctx.lineCap = 'butt'; }
    ctx.beginPath(); ctx.moveTo(first.x, first.y);
    for (let i = 1; i < mark.points.length; i++) ctx.lineTo(mark.points[i].x, mark.points[i].y);
    if (mark.points.length === 1) ctx.lineTo(first.x + .01, first.y);
    ctx.stroke();
    if (mark.tool === 'arrow') {
      const angle = Math.atan2(last.y - first.y, last.x - first.x), head = Math.max(12, mark.width * 4);
      ctx.beginPath(); ctx.moveTo(last.x, last.y);
      ctx.lineTo(last.x - head * Math.cos(angle - .48), last.y - head * Math.sin(angle - .48));
      ctx.lineTo(last.x - head * Math.cos(angle + .48), last.y - head * Math.sin(angle + .48));
      ctx.closePath(); ctx.fill();
    }
  }
  ctx.restore();
}
export function blurredTile(source:CanvasImageSource,width:number,height:number,scale:number,sourceRect?:{x:number;y:number;width:number;height:number}) {
  const tile=document.createElement('canvas');tile.width=Math.max(1,Math.round(width*scale));tile.height=Math.max(1,Math.round(height*scale));
  const ctx=tile.getContext('2d')!;ctx.fillStyle='#74747a';ctx.fillRect(0,0,tile.width,tile.height);
  ctx.filter=`blur(${18*scale}px)`;
  if(sourceRect)ctx.drawImage(source,sourceRect.x*scale,sourceRect.y*scale,sourceRect.width*scale,sourceRect.height*scale,-12*scale,-12*scale,tile.width+24*scale,tile.height+24*scale);
  else ctx.drawImage(source,-12*scale,-12*scale,tile.width+24*scale,tile.height+24*scale);
  return tile;
}
