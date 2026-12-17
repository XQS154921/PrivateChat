import { useState } from "react";
import { Download } from "lucide-react";
import { call, friendly } from "./api";

type Update = { version: string; size: number; notes: string };
export function UpdatePanel() {
  const [available, setAvailable] = useState<Update | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  async function check() {
    setBusy(true); setStatus("正在检查 GitHub 发行版…"); setAvailable(null);
    try {
      const latest = await call<Update | null>("check_update");
      setAvailable(latest);
      setStatus(latest ? "" : "已是最新版本");
    } catch (e) { setStatus(friendly(e)); }
    finally { setBusy(false); }
  }
  async function install(version: string) {
    setBusy(true); setStatus("正在下载并校验安装包…");
    try {
      await call("install_update", { version });
      setStatus("已打开系统安装程序，请按提示完成更新");
    } catch (e) { setStatus(friendly(e)); }
    finally { setBusy(false); }
  }
  return <div className="update-panel">
    <button className="settings-row" disabled={busy} onClick={() => void check()}>
      <Download size={20}/><span>检查更新<small>手动检查 GitHub 正式版</small></span>
    </button>
    {available && <div className="release-details">
      <strong>发现新版本 {available.version} · {(available.size / 1048576).toFixed(1)} MB</strong>
      <p>{available.notes}</p>
      <button disabled={busy} className="primary-button" onClick={() => void install(available.version)}>下载并安装</button>
    </div>}
    {status && <p role="status">{status}</p>}
  </div>;
}
