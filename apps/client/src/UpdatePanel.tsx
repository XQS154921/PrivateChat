import { useState, useSyncExternalStore } from "react";
import { Channel } from "@tauri-apps/api/core";
import { Download } from "lucide-react";
import { call, friendly } from "./api";

const lines = { auto:"自动切换", github:"GitHub 直连", proxy:"GH-Proxy · .com", backup:"GH-Proxy · .org" };
type Line = keyof typeof lines;
type Update = { source: Line; version: string; size: number; notes: string };
const stages = { resolving:"正在确认版本", connecting:"连接中", switching:"正在切换线路", downloading:"正在下载", verifying:"正在校验安装包", installing:"正在启动安装程序" };
type Progress = { phase:keyof typeof stages; source:Line|"net"; bytes:number; total:number; rate?:number };
let transfer:Progress|null=null;
const listeners=new Set<()=>void>();
function subscribe(fn:()=>void) { listeners.add(fn); return ()=>{listeners.delete(fn);}; }
function updateProgress(value:Progress|null) { transfer=value; listeners.forEach(fn=>fn()); }
function DownloadProgress({item}:{item:Progress}) {
  const pct=Math.min(100,Math.floor(item.bytes/item.total*100));
  const mb=(n:number)=>(n/1048576).toFixed(2);
  return <section className="update-progress">
    <div><strong>{stages[item.phase]}</strong><b>{pct}%</b></div>
    <progress aria-label="安装包下载进度" value={item.bytes} max={item.total}/>
    <div><small>{item.phase==="installing" ? "校验通过" : item.source==="net" ? "GHProxy.net" : lines[item.source]}</small>
    <small>{mb(item.bytes)} / {mb(item.total)} MiB</small></div>
    {!!item.rate && item.phase==="downloading" && <div className="update-rate">
      <small>{item.rate>1048576?mb(item.rate)+" MiB/s":Math.round(item.rate/1024)+" KiB/s"}</small>
      <small>预计剩余 {Math.max(1,Math.ceil((item.total-item.bytes)/item.rate))} 秒</small>
    </div>}
  </section>;
}
export function UpdatePanel() {
  const current=useSyncExternalStore(subscribe,()=>transfer);
  const [source, setSource] = useState<Line>(() => {
    const saved = localStorage.getItem("update-line");
    return saved && Object.hasOwn(lines,saved) ? saved as Line : "auto";
  });
  const [available, setAvailable] = useState<Update | null>(null);
  const [checking, setBusy] = useState(false);
  const busy=checking || !!current;
  const [status, setStatus] = useState("");
  async function check() {
    setBusy(true); setStatus("正在检查发行版…"); setAvailable(null);
    try {
      const latest = await call<Update | null>("check_update", {source});
      setAvailable(latest);
      setStatus(latest ? "" : "已是最新版本");
    } catch (e) { setStatus(friendly(e)); }
    finally { setBusy(false); }
  }
  async function install(version: string) {
    if (!available || transfer) return;
    setStatus("");
    const progress = new Channel<Progress>();
    let live=true;
    let start=performance.now(), bytes=0;
    progress.onmessage = item=>{
      if (!live) return;
      const now=performance.now();
      if (item.phase!=="downloading" || item.bytes<bytes || transfer?.phase!=="downloading") {
        start=now; bytes=item.bytes;
      }
      const rate=now-start>400 ? (item.bytes-bytes)*1000/(now-start) : 0;
      updateProgress({...item,rate});
    };
    updateProgress({phase:"resolving",source,bytes:0,total:available.size});
    try {
      await call("install_update", { version, source, progress });
      setStatus("已打开系统安装程序，请按提示完成更新");
    } catch (e) { setStatus(friendly(e)); }
    finally { live=false; updateProgress(null); }
  }
  return <div className="update-panel">
    <label className="settings-row"><Download size={20}/><span>更新线路<small>
      {source==="github" ? "仅连接 GitHub" : /Android/i.test(navigator.userAgent) ? "第三方镜像可见请求 IP 和版本，安装前核对应用签名" : "版本校验值来自 GitHub，安装包可通过第三方镜像下载"}
    </small></span>
    <select aria-label="更新线路" disabled={busy} value={source} onChange={e=>{
      const value=e.target.value as Line;
      setSource(value); setAvailable(null); setStatus(""); localStorage.setItem("update-line",value);
    }}>
      {Object.entries(lines).map(([key,label])=><option key={key} value={key}>{label}</option>)}
    </select></label>
    <button className="settings-row" disabled={busy} onClick={() => void check()}>
      <Download size={20}/><span>检查更新<small>{source==="auto" ? "直连失败时自动尝试镜像" : lines[source]}</small></span>
    </button>
    {available && <div className="release-details">
      <strong>发现新版本 {available.version} · {(available.size / 1048576).toFixed(1)} MiB</strong>
      <p>版本信息来自 {lines[available.source]}</p>
      <div className="release-notes">{available.notes.split(/\r?\n/).map((line,i)=>line.startsWith("## ")?<strong key={i}>{line.slice(3)}</strong>:line.trim()?<div key={i}>{line.replace(/^- /,"• ")}</div>:null)}</div>
      <button disabled={busy} className="primary-button" onClick={() => void install(available.version)}>下载并安装</button>
    </div>}
    {current && <DownloadProgress item={current}/>}
    {status && <p role="status">{status}</p>}
  </div>;
}
