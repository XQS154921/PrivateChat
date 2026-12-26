import { useEffect, useRef, useState } from "react";
import { Image, ChevronLeft, ChevronRight, Maximize, ZoomIn, ZoomOut } from "lucide-react";
import { call, preview } from "./api";

// Load only visible thumbnails. Avoid copying full-size pictures through the WebView bridge.
let queue = Promise.resolve();
export function PictureButton({ id, name, onOpen, disabled = false }: {
  id: string | number; name: string; onOpen: () => void; disabled?: boolean;
}) {
  const node = useRef<HTMLButtonElement>(null);
  const [src, setSrc] = useState("");
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (preview) return;
    let live = true;
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      observer.disconnect();
      queue = queue.then(async () => {
        if (!live) return;
        try {
          const url = await call<string>(typeof id === "string" ? "preview_image" : "preview_selection", { id, thumbnail: true });
          if (live) setSrc(url);
        } catch { if (live) setFailed(true); }
      });
    });
    observer.observe(node.current!);
    return () => { live = false; observer.disconnect(); };
  }, [id]);
  if (failed && typeof id === "string") return <small>本机暂无缩略图</small>;
  return <button ref={node} className="picture-button" type="button" aria-label={`预览 ${name}`} disabled={disabled} onClick={onOpen}>
    {src ? <img src={src} alt={name}/> : <Image size={20}/>}
  </button>;
}

type PictureId = string | number;
export type Gallery = { id: PictureId; ids: PictureId[] };
const fit = { scale: 1, x: 0, y: 0 };

export function PictureViewer({ gallery }: { gallery: Gallery }) {
  const ids = gallery.ids.includes(gallery.id) ? gallery.ids : [gallery.id];
  const [index, setIndex] = useState(() => ids.indexOf(gallery.id));
  const id = ids[index];
  const [loaded, setLoaded] = useState<{ id: PictureId; url?: string }>();
  const [view, setView] = useState(fit);
  const stage = useRef<HTMLDivElement>(null);
  const photo = useRef<HTMLImageElement>(null);
  type Point = { x: number; y: number };
  const fingers = useRef(new Map<number, Point>());
  const gesture = useRef<{ center: Point; distance: number; start: typeof fit; swipe: boolean } | null>(null);
  function measure() {
    const [a,b] = fingers.current.values();
    if (!b) return { center: a, distance: 0 };
    return { center: { x:(a.x+b.x)/2, y:(a.y+b.y)/2 }, distance:Math.max(1,Math.hypot(a.x-b.x,a.y-b.y)) };
  }
  function release(pointer: number) {
    if (!fingers.current.delete(pointer)) return;
    gesture.current = fingers.current.size ? { ...measure(), start:view, swipe:false } : null;
  }
  const wheel = useRef({ distance: 0, time: 0, switched: false });
  const current = loaded?.id === id ? loaded : undefined;
  const count = ids.length;

  useEffect(() => {
    let active = true;
    setLoaded(undefined);
    call<string>(typeof id === "string" ? "preview_image" : "preview_selection", { id, thumbnail: false })
      .then(url => { if (active) setLoaded({ id, url }); })
      .catch(() => { if (active) setLoaded({ id }); });
    return () => { active = false; };
  }, [id]);

  useEffect(() => {
    const node = stage.current!;
    function move(step: number) {
      const next = Math.min(count - 1, Math.max(0, index + step));
      if (next === index) return;
      fingers.current.clear(); gesture.current = null;
      setView(fit);
      setIndex(next);
    }
    function constrain(v: typeof fit) {
      const img = photo.current;
      if (!img || v.scale <= 1) return fit;
      const dx = Math.max(0, (img.offsetWidth * v.scale - node.clientWidth) / 2);
      const dy = Math.max(0, (img.offsetHeight * v.scale - node.clientHeight) / 2);
      return { scale: v.scale, x: Math.min(dx, Math.max(-dx, v.x)), y: Math.min(dy, Math.max(-dy, v.y)) };
    }
    function zoom(factor: number, event?: MouseEvent) {
      const rect = node.getBoundingClientRect();
      const x = event ? event.clientX - rect.left - rect.width / 2 : 0;
      const y = event ? event.clientY - rect.top - rect.height / 2 : 0;
      setView(v => {
        const scale = Math.max(1, Math.min(12, v.scale * factor));
        return constrain({ scale, x: x - (x - v.x) * scale / v.scale, y: y - (y - v.y) * scale / v.scale });
      });
    }
    function scroll(e: WheelEvent) {
      e.preventDefault();
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? node.clientHeight : 1;
      if (Math.abs(e.deltaX) > Math.abs(e.deltaY) && !e.ctrlKey) {
        if (gesture.current) return;
        if (node.dataset.zoomed === "true") {
          setView(v => constrain({ ...v, x: v.x - e.deltaX * unit, y: v.y - e.deltaY * unit }));
          return;
        }
        const w = wheel.current;
        if (e.timeStamp - w.time > 180) { w.distance = 0; w.switched = false; }
        w.time = e.timeStamp;
        w.distance += e.deltaX * unit;
        if (!w.switched && Math.abs(w.distance) >= 55) {
          w.switched = true;
          move(Math.sign(w.distance));
        }
      } else zoom(Math.exp(Math.max(-0.55, Math.min(0.55, -e.deltaY * unit * (e.ctrlKey ? .01 : .002)))), e);
    }
    function key(e: KeyboardEvent) {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === "ArrowLeft") move(-1);
      else if (e.key === "ArrowRight") move(1);
      else if (e.key === "+" || e.key === "=") zoom(1.25);
      else if (e.key === "-") zoom(.8);
      else if (e.key === "0") setView(fit);
      else return;
      e.preventDefault();
    }
    actions.current = { move, zoom, constrain };
    const resize = new ResizeObserver(() => setView(v => constrain(v)));
    resize.observe(node);
    node.addEventListener("wheel", scroll, { passive: false });
    window.addEventListener("keydown", key);
    return () => {
      resize.disconnect();
      node.removeEventListener("wheel", scroll);
      window.removeEventListener("keydown", key);
    };
  }, [count, index]);

  const actions = useRef({
    move: (_step: number) => {},
    zoom: (_factor: number, _event?: MouseEvent) => {},
    constrain: (v: typeof fit) => v,
  });
  return <div className="picture-viewer">
    <div className="picture-scroll" ref={stage} data-zoomed={view.scale > 1}
      onDoubleClick={e => view.scale > 1 ? setView(fit) : actions.current.zoom(2, e.nativeEvent)}
      onPointerDown={e => {
        if (e.button !== 0 || fingers.current.size >= 2) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        fingers.current.set(e.pointerId, {x:e.clientX, y:e.clientY});
        gesture.current = { ...measure(), start:view, swipe:fingers.current.size === 1 && view.scale === 1 };
      }}
      onPointerMove={e => {
        const g = gesture.current;
        if (!g || !fingers.current.has(e.pointerId)) return;
        fingers.current.set(e.pointerId, {x:e.clientX,y:e.clientY});
        if (g.swipe) return;
        const {center,distance} = measure();
        const scale = g.distance ? Math.min(12,Math.max(1,g.start.scale*distance/g.distance)) : g.start.scale;
        const r = e.currentTarget.getBoundingClientRect();
        const ratio = scale/g.start.scale;
        const cx = r.left+r.width/2, cy = r.top+r.height/2;
        setView(actions.current.constrain({ scale,
          x:center.x-cx-(g.center.x-cx-g.start.x)*ratio,
          y:center.y-cy-(g.center.y-cy-g.start.y)*ratio }));
      }}
      onPointerUp={e => {
        const g = gesture.current;
        if (!fingers.current.has(e.pointerId)) return;
        release(e.pointerId);
        if (!g?.swipe) return;
        const dx = e.clientX - g.center.x;
        if (Math.abs(dx) > Math.max(48, Math.abs(e.clientY - g.center.y) * 1.4)) actions.current.move(-Math.sign(dx));
      }}
      onPointerCancel={e => release(e.pointerId)}
      onLostPointerCapture={e => release(e.pointerId)}>
      {!current ? <span role="status">正在加载图片…</span> : !current.url ? <span role="alert">无法显示这张图片</span> :
        <img key={id} ref={photo} draggable={false} src={current.url} alt="图片预览"
          style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})` }}
          onError={() => setLoaded({ id })}/>}
    </div>
    <div className="picture-controls">
      {count > 1 && <>
        <button aria-label="上一张" disabled={index === 0} onClick={() => actions.current.move(-1)}><ChevronLeft size={19}/></button>
        <span aria-live="polite">{index + 1} / {count}</span>
        <button aria-label="下一张" disabled={index === count - 1} onClick={() => actions.current.move(1)}><ChevronRight size={19}/></button>
      </>}
      <button aria-label="缩小" disabled={view.scale === 1} onClick={() => actions.current.zoom(.8)}><ZoomOut size={18}/></button>
      <span>{Math.round(view.scale * 100)}%</span>
      <button aria-label="放大" disabled={!current?.url || view.scale >= 12} onClick={() => actions.current.zoom(1.25)}><ZoomIn size={18}/></button>
      <button aria-label="适应窗口" title="适应窗口 (0)" onClick={() => setView(fit)}><Maximize size={17}/></button>
    </div>
  </div>;
}
