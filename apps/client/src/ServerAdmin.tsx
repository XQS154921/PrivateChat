import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, RefreshCw, ShieldCheck, Trash2 } from "lucide-react";
import { call, friendly } from "./api";
import { avatarTone, initial } from "./avatar";

type Member = { mailboxId: string; displayName: string | null; lastSeen: number | null; createdAt: number; online: boolean };
const date = (ts: number) => new Date(ts * 1000).toLocaleString("zh-CN", { hour12: false });

type AdminProps = { self: string; relay: string; back: () => void; changed: () => void };

export function ServerAdmin(props: AdminProps) {
  const [until, setUntil] = useState(0);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const started = useRef(false);
  const logout = useCallback((reason = "") => {
    setUntil(0); setPassword(""); setError(reason);
    if (started.current) {
      started.current = false;
      void call("admin_logout").catch(() => {});
    }
  }, []);
  useEffect(() => () => {
    if (started.current) void call("admin_logout").catch(() => {});
  }, []);
  useEffect(() => {
    if (!until) return;
    const expire = () => { if (Date.now() >= until) logout("登录已过期，请重新输入管理密码"); };
    const timer = window.setTimeout(expire, Math.max(0, until - Date.now()));
    document.addEventListener("visibilitychange", expire);
    return () => { window.clearTimeout(timer); document.removeEventListener("visibilitychange", expire); };
  }, [until, logout]);

  if (until) return <MemberPanel {...props} logout={logout}/>;
  return <div className="settings-content manage">
    <header><button className="icon-button" aria-label="返回设置" onClick={props.back}><ArrowLeft/></button>
      <h1 id="dialog-title">服务器管理</h1>
    </header>
    <form className="settings-group admin-login" autoComplete="off" onSubmit={async e => {
      e.preventDefault();
      if (!password || busy) return;
      setError(""); setBusy(true); started.current = true;
      setPassword("");
      try {
        const seconds = await call<number>("admin_login", { password });
        setUntil(Date.now() + seconds * 1000);
      } catch (e) { started.current = false; setError(friendly(e)); }
      finally { setBusy(false); }
    }}>
      <div className="admin-summary"><ShieldCheck size={25}/><strong>管理员登录</strong></div>
      <div className="admin-host"><small>当前中继服务器</small><strong>{props.relay}</strong></div>
      <label>管理密码<input className="manage-input" type="password" autoComplete="off" required
        value={password} onChange={e => setPassword(e.target.value)} placeholder="请输入服务器管理密码" disabled={busy}/></label>
      {error && <p role="alert">{error}</p>}
      <button className="primary-button" type="submit" disabled={busy || !password}>{busy ? "正在登录…" : "登录管理后台"}</button>
      <p>请核对服务器地址再输入密码。密码仅用于本次登录，离开管理页或登录满 15 分钟后需重新验证。</p>
    </form>
  </div>;
}

function MemberPanel({ self, back, changed, logout }: AdminProps & { logout: (reason?: string) => void }) {
  const [members, setMembers] = useState<Member[]>([]);
  const [query, setQuery] = useState("");
  const [notice, setNotice] = useState("");
  const [target, setTarget] = useState<Member>();
  const [busy, setBusy] = useState(true);
  const [refresh, setRefresh] = useState(0);
  const [limit, setLimit] = useState(50);
  useEffect(() => {
    let live = true;
    setBusy(true);
    call<Member[]>("admin_members").then(data => { if (live) setMembers(data); })
      .catch(e => { if (live) logout(friendly(e)); })
      .finally(() => { if (live) setBusy(false); });
    return () => { live = false; };
  }, [refresh, logout]);
  async function remove(member: Member) {
    if (busy || member.mailboxId === self) return;
    setBusy(true); setNotice("");
    try {
      await call("remove_member", { id: member.mailboxId });
      setMembers(current => current.filter(m => m.mailboxId !== member.mailboxId));
      setNotice("已移除 " + (member.displayName || member.mailboxId.slice(0, 8)));
      changed();
    } catch (e) { logout(friendly(e)); }
    finally { setBusy(false); setTarget(undefined); }
  }
  const filter = query.trim().toLowerCase();
  const rows = members.filter(m => [m.displayName, m.mailboxId].some(v => v?.toLowerCase().includes(filter)))
    .sort((a,b) => (a.lastSeen ?? 0) - (b.lastSeen ?? 0));
  return <div className="settings-content manage">
    <header><button className="icon-button" aria-label="返回设置" onClick={back}><ArrowLeft/></button>
      <h1 id="dialog-title">服务器管理</h1>
      <button className="text-button" onClick={() => logout()}>退出管理</button>
      <button className="icon-button" disabled={busy || !!target} aria-label="刷新成员" onClick={() => { setNotice(""); setRefresh(n => n + 1); }}><RefreshCw size={19}/></button>
    </header>
    {notice && <p role="status">{notice}</p>}
    {target ? <div className="settings-group remove-panel">
      <h2>确认移除此设备？</h2>
      <strong>{target.displayName || "未设置昵称"}</strong><code>{target.mailboxId}</code>
      <p>移除后这台设备不能再收发消息。它的待收消息和上传到中继的文件会被清理，其他收件人也无法继续下载这些文件。已保存到手机的记录不会删除。</p>
      <p>操作无法撤销。开放注册时，对方仍可注册新身份。</p>
      <div className="button-line"><button disabled={busy} className="secondary-button" onClick={() => setTarget(undefined)}>取消</button>
        <button className="danger-action" disabled={busy} onClick={() => void remove(target)}>{busy ? "移除中…" : "确认移除"}</button></div>
    </div> : members.length > 0 ? <>
      <div className="admin-summary"><ShieldCheck size={21}/>{members.length} 台设备 · {members.filter(m => m.online).length} 台在线</div>
      <input className="manage-input" type="search" placeholder="搜索昵称或设备邮箱 ID" aria-label="搜索服务器成员" value={query} onChange={e => { setQuery(e.target.value); setLimit(50); }}/>
      <h2>成员设备 · 最久未活跃的排在前面</h2>
      <section className="settings-group">
        {rows.slice(0,limit).map(m => <div className="settings-row admin-row" key={m.mailboxId}>
          <span className={"avatar " + avatarTone(m.mailboxId)}>{initial(m.displayName || "?")}</span>
          <span><strong>{m.displayName || "未设置昵称"}</strong> <em>{m.online ? "在线" : "离线"}</em>
            <small>{m.mailboxId}</small><small>{m.lastSeen ? "最后在线 " + date(m.lastSeen) : "尚无在线记录"}</small>
            <small>注册于 {date(m.createdAt)}</small>
          </span>
          {m.mailboxId === self ? <b>本机</b> : <button disabled={busy} className="text-danger" onClick={() => { setNotice(""); setTarget(m); }}>
            <Trash2 size={16}/>移除</button>}
        </div>)}
        {!rows.length && <p>没有匹配的成员</p>}
        {rows.length > limit && <button className="text-button" onClick={() => setLimit(n => n + 50)}>显示更多</button>}
      </section>
    </> : <p>{busy ? "正在获取成员…" : "暂无成员"}</p>}
  </div>;
}
