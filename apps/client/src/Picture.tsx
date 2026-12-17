import { useEffect, useRef, useState } from "react";
import { Image, ZoomIn, ZoomOut } from "lucide-react";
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

export function PictureViewer({ src }: { src: string }) {
  const [large, setLarge] = useState(false);
  const [failed, setFailed] = useState(false);
  return <div className="picture-viewer">
    {failed ? <p role="alert">无法显示这张图片</p> : <>
      <button className="picture-zoom" onClick={() => setLarge(!large)}>
        {large ? <ZoomOut size={17}/> : <ZoomIn size={17}/>}{large ? "适应屏幕" : "放大"}
      </button>
      <div className="picture-scroll"><img className={large ? "enlarged" : ""} src={src} alt="图片预览"
        onError={() => setFailed(true)} onDoubleClick={() => setLarge(!large)}/></div>
    </>}
  </div>;
}
