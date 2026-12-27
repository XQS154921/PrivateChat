import { useState } from "react";
import { Download } from "lucide-react";
import { call, friendly } from "./api";

const lines = { auto:"自动切换", github:"GitHub 直连", proxy:"GH-Proxy · .com", backup:"GH-Proxy · .org" };
type Line = keyof typeof lines;
type Update = { source: Line; version: string; size: number; notes: string };
export function UpdatePanel() {
  const [source, setSource] = useState<Line>(() => {
    const saved = localStorage.getItem("update-line");
    return saved && Object.hasOwn(lines,saved) ? saved as Line : "auto";
  });
  const [available, setAvailable] = useState<Update | null>(null);
  const [busy, setBusy] = useState(false);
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
    setBusy(true); setStatus("正在下载并校验安装包…");
    try {
      await call("install_update", { version, source });
      setStatus("已打开系统安装程序，请按提示完成更新");
    } catch (e) { setStatus(friendly(e)); }
    finally { setBusy(false); }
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
      <strong>发现新版本 {available.version} · {(available.size / 1048576).toFixed(1)} MB</strong>
      <p>版本信息来自 {lines[available.source]}</p>
      <p>{available.notes}</p>
      <button disabled={busy} className="primary-button" onClick={() => void install(available.version)}>下载并安装</button>
    </div>}
    {status && <p role="status">{status}</p>}
  </div>;
}
