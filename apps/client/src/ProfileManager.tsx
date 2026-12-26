import { useEffect, useState } from "react";
import { ArchiveRestore, DatabaseBackup, PlusCircle, Server } from "lucide-react";
import { call, friendly, type Snapshot } from "./api";
import { contactRemarksKey } from "./contactRemarks";

type Profile = { id: string; name: string; mailbox: string; relay: string; active: boolean };
const preferenceKeys = (id: string) => ["privatechat.appearance.v1", "chat.pins." + id, contactRemarksKey(id)];

export function ProfileManager({snapshot,connect,showProfiles,showBackup}: {showProfiles: boolean; showBackup: boolean; snapshot: Snapshot; connect: () => void}) {
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [mode, setMode] = useState<"backup" | "restore" | null>(null);
  const [includeHistory, setIncludeHistory] = useState(true);
  const [includeFiles, setIncludeFiles] = useState(true);
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [busy,setBusy] = useState(false);
  const [status,setStatus] = useState("");
  useEffect(() => {
    call<Profile[]>("profiles").then(setProfiles).catch(e => setStatus(friendly(e)));
  }, [snapshot.mailboxId]);

  function choose(next: typeof mode) {
    setMode(next);
    setIncludeHistory(true);
    setIncludeFiles(true);
    setPassword("");
    setAgain("");
    setStatus("");
  }
  async function run(id?: string) {
    if (busy) return;
    setBusy(true);
    setStatus("");
    try {
      if (id) {
        await call("switch_profile", {id});
        location.reload();
      } else if (mode === "backup" && snapshot.mailboxId) {
        if (password !== again) { setStatus("两次密码不一致"); return; }
        const settings = JSON.stringify(preferenceKeys(snapshot.mailboxId).map(key => localStorage.getItem(key)));
        if (await call<boolean>("backup_profile", {password, settings, includeHistory, includeFiles: includeHistory && includeFiles})) {
          choose(null);
          setStatus("已保存加密备份，请单独保管密码");
        }
      } else if (mode === "restore") {
        const settings = await call<string | null>("restore_profile", {password});
        if (settings === null) return;
        try {
          const account = await call<Snapshot>("get_snapshot");
          const values: unknown = JSON.parse(settings);
          if (account.mailboxId && Array.isArray(values)) {
            preferenceKeys(account.mailboxId).forEach((key,i) => {
              if (typeof values[i] === "string") localStorage.setItem(key, values[i]);
            });
          }
        } catch { window.alert("资料已还原，部分显示偏好未能恢复。"); }
        location.reload();
      }
    } catch (e) { setStatus(friendly(e)); }
    finally { setBusy(false); }
  }
  return <>
    <div hidden={!showProfiles || !snapshot.mailboxId}>
    <h2>切换身份</h2>
    <section className="settings-group">
      {profiles.map(p => <button key={p.id} className="settings-row" disabled={busy || p.active} onClick={() => void run(p.id)}>
        <Server size={19}/><span>{p.name} · {p.mailbox.slice(0,8)}<small>{p.relay}</small></span>
        <strong>{p.active ? "当前" : "切换"}</strong>
      </button>)}
      {snapshot.mailboxId && <button className="settings-row" disabled={busy} onClick={connect}>
        <PlusCircle size={19}/><span>添加服务器<small>保留旧资料，在新中继创建独立身份。仅当前身份收信。</small></span>
      </button>}
    </section>
    </div>
    <div hidden={!showBackup}>
    <h2>加密备份与还原</h2>
    <section className="settings-group">
      {snapshot.mailboxId && <button className="settings-row" disabled={busy} onClick={() => choose("backup")}>
        <DatabaseBackup size={19}/><span>备份当前身份<small>可选聊天记录与附件，始终保留联系人、备注、置顶和外观</small></span>
      </button>}
      <button className="settings-row" disabled={busy} onClick={() => choose("restore")}>
        <ArchiveRestore size={19}/><span>从备份还原<small>另存为独立资料并切换，保留原资料。仅使用自己的 .pcbak 文件。</small></span>
      </button>
      {mode && <form className="dialog-form" onSubmit={e => { e.preventDefault(); void run(); }}>
        {mode === "backup" && <fieldset className="backup-options">
          <legend>备份内容</legend>
          <label><input type="checkbox" checked={includeHistory} onChange={e => setIncludeHistory(e.target.checked)}/>
            <span>聊天记录<small>当前身份的全部本机会话，包括文字和附件信息</small></span></label>
          <label><input type="checkbox" disabled={!includeHistory} checked={includeHistory && includeFiles} onChange={e => setIncludeFiles(e.target.checked)}/>
            <span>包含本机附件<small>{includeHistory ? "已下载文件、发送缓存、预览图和未完成分块" : "勾选聊天记录后可用"}</small></span></label>
          <p>{!includeHistory ? "仅迁移身份、联系人和偏好，不包含会话。" : includeFiles ? "未下载的原文件和外部另存文件不在备份内。" : "保留聊天文字和文件信息。已接收的原文件可能无法重新下载。"}</p>
        </fieldset>}
        <label>{mode === "backup" ? "设置备份密码" : "备份密码"}
          <input type="password" required minLength={10} maxLength={256} autoComplete="off" placeholder="至少 10 个字符" value={password} onChange={e => setPassword(e.target.value)}/>
        </label>
        {mode === "backup" && <label>再次输入密码<input type="password" required autoComplete="off" value={again} onChange={e => setAgain(e.target.value)}/></label>}
        <p className="field-help">{mode === "backup" ? "请先暂停传输。密码丢失无法找回，请选择新文件保存。" : "还原后仍连接原中继。请先退出旧设备，避免两个客户端同时使用同一信箱。"}</p>
        <div className="dialog-actions">
          <button type="button" className="secondary-button" disabled={busy} onClick={() => choose(null)}>取消</button>
          <button className="primary-button" disabled={busy}>{busy ? "处理中…" : mode === "backup" ? "选择保存位置" : "选择文件并还原"}</button>
        </div>
      </form>}
      {status && <p role="status" className="field-help">{status}</p>}
    </section>
    </div>
  </>;
}
