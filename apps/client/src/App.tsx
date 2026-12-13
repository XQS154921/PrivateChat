import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { ArrowLeft, Check, ChevronDown, Clipboard, FileLock2, ImagePlus, KeyRound, LockKeyhole, MessageCircle, Paperclip, Plus, RefreshCw, Search, Send, Server, Settings2, ShieldAlert, ShieldCheck, UserPlus, UsersRound, X } from "lucide-react";
import { AttachmentCard, type Action } from "./AttachmentCard";
import { call, clock, day, demo, empty, friendly, preview, samples, type FileView, type Message, type Snapshot } from "./api";
import "./styles.css";

const titles = { connect: "连接自建服务器", contact: "添加联系人", device: "本机设备", verify: "核验设备身份", file: "指定收件人", revoke: "撤销文件", image: "查看图片" };
type Modal = keyof typeof titles;
const first = (name: string) => Array.from(name)[0]?.toUpperCase();

function App() {
  const [snapshot, setSnapshot] = useState(preview ? demo : empty);
  const [loading, setLoading] = useState(!preview);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [modal, setModal] = useState<Modal | null>(null);
  const [peer, setPeer] = useState(preview ? "demo" : "");
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [offline, setOffline] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [invite, setInvite] = useState("");
  const [mobileOpen, setMobileOpen] = useState(false);
  const [drafts, setDrafts] = useState<Record<string,string>>({});
  const [messages, setMessages] = useState<Message[]>(preview ? samples : []);
  const [hasOlder, setHasOlder] = useState(false);
  const [sending, setSending] = useState<number[]>([]);
  const [working, setWorking] = useState<string[]>([]);
  const [targets, setTargets] = useState<string[]>([]);
  const [image, setImage] = useState(false);
  const [picture, setPicture] = useState("");
  const [removal, setRemoval] = useState<FileView | null>(null);
  const [staging, setStaging] = useState(false);
  const [revision, setRevision] = useState(0);
  const [visible, setVisible] = useState(!document.hidden);
  const dialogRef = useRef<HTMLElement>(null);
  const scroll = useRef<HTMLElement>(null);
  const atBottom = useRef(true);
  const polling = useRef(false);
  const queued = useRef(false);
  const snapshotRequest = useRef(0);
  const active = snapshot.contacts.find(c => c.mailboxId === peer);
  const draft = drafts[peer] ?? "";
  const configured = !!snapshot.mailboxId;
  const contacts = snapshot.contacts.filter(c => c.displayName.toLowerCase().includes(query.trim().toLowerCase()));
  const open = (next: Modal | null) => { setError(""); setModal(next); if (next !== "image") setPicture(""); if (next === "contact" || next === null) setInvite(""); };
  const failed = (e: unknown) => setError(friendly(e));
  const changePeer = (id: string) => {
    if (id !== peer) { setMessages([]); setHasOlder(false); setPeer(id); }
    atBottom.current = true;
    setMobileOpen(true);
  };
  const refresh = useCallback(async () => {
    if (preview) return;
    const n = ++snapshotRequest.current;
    const value = await call<Snapshot>("get_snapshot");
    if (n !== snapshotRequest.current) return;
    setSnapshot(value);
    setPeer(prev => prev || value.contacts[0]?.mailboxId || "");
    setRevision(r => r + 1);
  }, []);
  useEffect(() => { refresh().catch(failed).finally(() => setLoading(false)); }, [refresh]);
  useEffect(() => {
    const onVisibility = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);
  const poll = useCallback(async (manual = false) => {
    if (polling.current || preview) return;
    polling.current = true;
    if (manual) setRefreshing(true);
    try {
      const count = await call<number>("poll_inbox");
      setOffline(false);
      if (count || manual) await refresh();
      if (manual) setNotice(count ? `收到 ${count} 条消息` : "信箱已刷新");
    } catch (e) {
      setOffline(true);
      if (manual) failed(e);
      await refresh().catch(failed);
    } finally { polling.current = false; setRefreshing(false); }
  }, [refresh]);
  useEffect(() => {
    if (!configured || !visible) return;
    void poll();
    const timer = window.setInterval(() => void poll(), offline ? 10000 : 1800);
    return () => clearInterval(timer);
  }, [configured, visible, poll, offline]);
  useEffect(() => {
    if (!working.length) return;
    const timer = window.setInterval(() => setRevision(v => v + 1), 750);
    return () => clearInterval(timer);
  }, [working]);
  useEffect(() => {
    if (!peer || preview) return;
    let cancelled = false;
    call<Message[]>("history", { peer, before: null }).then(async page => {
      if (cancelled) return;
      setMessages(previous => {
        const older = previous.filter(m => m.seq < (page[0]?.seq ?? 0));
        return [...older, ...page];
      });
      if (page.length >= 60) setHasOlder(true);
      const through = page.at(-1)?.seq;
      if (visible && through && scroll.current?.clientHeight && active?.unread) {
        await call("mark_read", { peer, through });
        if (!cancelled) setSnapshot(s => ({ ...s, contacts: s.contacts.map(c => c.mailboxId === peer ? { ...c, unread: 0 } : c) }));
      }
    }).catch(failed);
    return () => { cancelled = true; };
  }, [peer, revision, mobileOpen, visible, active?.unread]);
  async function older() {
    const before = messages[0]?.seq;
    const page = await call<Message[]>("history", { peer, before });
    if (scroll.current?.dataset.peer !== peer) return;
    atBottom.current = false;
    setMessages(prev => [...page, ...prev.filter(m => m.seq >= before)]);
    setHasOlder(page.length === 60);
  }
  useLayoutEffect(() => {
    if (atBottom.current && scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight;
  }, [messages, mobileOpen]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(""), 3000);
    return () => clearTimeout(timer);
  }, [notice]);
  useEffect(() => {
    if (!modal) return;
    const dialog = dialogRef.current!;
    const last = document.activeElement as HTMLElement;
    const controls = () => [...dialog.querySelectorAll<HTMLElement>("button:enabled,input:enabled,textarea:enabled")];
    controls()[0]?.focus();
    function key(e: KeyboardEvent) {
      if (e.key === "Escape") open(null);
      if (e.key !== "Tab") return;
      const list = controls();
      if (document.activeElement === (e.shiftKey ? list.at(0) : list.at(-1))) {
        e.preventDefault(); (e.shiftKey ? list.at(-1) : list.at(0))?.focus();
      }
    }
    document.addEventListener("keydown", key);
    return () => { document.removeEventListener("keydown", key); last?.focus(); };
  }, [modal]);
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    const form = Object.fromEntries(new FormData(e.currentTarget));
    setBusy(true); setError("");
    try {
      if (modal === "connect") await call("enroll_device", form);
      if (modal === "contact") { const id = await call<string>("add_contact", form); changePeer(id); setQuery(""); }
      if (modal === "verify" && active) await call("verify", { peer, code: active.code });
      if (modal === "revoke" && removal) await call("revoke", { id: removal.id });
      await refresh(); open(null);
      if (modal === "verify") void poll(true);
    } catch (e) { failed(e); } finally { setBusy(false); }
  }
  async function retry(seq: number) {
    setSending(prev => [...prev, seq]);
    try { await call("send_text", { seq }); }
    catch (e) { failed(e); }
    finally { setSending(prev => prev.filter(id => id !== seq)); await refresh().catch(failed); }
  }
  async function send() {
    if (!active?.verified || !draft.trim() || queued.current) return;
    queued.current = true;
    setError(""); atBottom.current = true;
    try {
      if (preview) {
        setMessages(prev => [...prev, { seq: prev.length + 1, mine: true, at: Math.floor(Date.now() / 1000), body: draft, state: "demo", file: null }]);
        setSnapshot(s => ({ ...s, contacts: [{ ...s.contacts[0], last: draft }] }));
      } else {
        const seq = await call<number>("queue_text", { peer, text: draft });
        void retry(seq); void refresh().catch(failed);
      }
      setDrafts(d => d[peer] === draft ? { ...d, [peer]: "" } : d);
    } catch (e) { failed(e); } finally { queued.current = false; }
  }
  async function transfer(id: string) {
    setWorking(prev => [...prev, id]);
    try { await call("transfer", { id }); }
    catch (e) { failed(e); }
    finally { setWorking(prev => prev.filter(item => item !== id)); await refresh().catch(failed); }
  }
  async function pick() {
    open(null); setStaging(true);
    try {
      const id = await call<string | null>("pick_file", { peers: targets, image });
      if (id) { atBottom.current = true; await refresh(); void transfer(id); }
    } catch (e) { failed(e); } finally { setStaging(false); }
  }
  async function act(action: Action, file: FileView) {
    if (preview) { setNotice("演示附件不会下载或上传"); return; }
    setError("");
    if (action === "revoke") { setRemoval(file); open("revoke"); return; }
    if (action === "transfer") { await transfer(file.id); return; }
    try {
      if (action === "preview_image") { setPicture(await call<string>(action, { id: file.id })); open("image"); }
      if (action === "pause") { await call(action, { id: file.id }); setNotice("当前分块结束后暂停"); }
      if (action === "export_file" && await call<boolean>(action, { id: file.id })) setNotice("已另存到所选位置");
    } catch (e) { failed(e); }
  }
  const attachment = (isImage: boolean) => { setImage(isImage); setTargets([peer]); open("file"); };
  const device = () => open(configured || preview ? "device" : "connect");
  const add = () => open(configured || preview ? "contact" : "connect");
  const copy = async () => {
    try { await navigator.clipboard.writeText(invite); setNotice("已复制我的地址卡"); }
    catch { setNotice("请长按或选中地址卡手动复制"); }
  };
  async function handleContactRequest(peerId: string, accept: boolean) {
    try {
      await call(accept ? "accept_contact_request" : "reject_contact_request", { peer: peerId });
      await refresh();
      if (accept) { changePeer(peerId); setNotice("已添加为待核验联系人，请核对安全码后再聊天"); }
    } catch (e) { failed(e); }
  }
  if (loading) return <main className="loading-screen"><MessageCircle size={22} />正在打开本机空间…</main>;
  return <div className={`app-shell ${mobileOpen ? "mobile-chat-open" : ""}`}>
    <aside className="sidebar" aria-label="联系人列表">
      <div className="brand-row"><div className="brand-mark"><MessageCircle size={20}/><span/></div><div className="brand-copy"><strong>Private Chat</strong><span>私密 · 轻量 · 自托管</span></div></div>
      <div className="server-card">
        <div className={`server-icon ${configured && !offline ? "is-ready" : ""}`}><Server size={17}/></div>
        <div className="server-copy"><strong>{preview ? "界面预览" : offline ? "暂时离线 · 自动重连中" : configured ? "自建中继" : "尚未连接"}</strong><span title={snapshot.relayUrl ?? ""}>{preview ? "演示数据仅保留在此页面" : snapshot.relayUrl ?? "先连接你的中继服务"}</span></div>
        <button className="icon-button" aria-label="服务器设置" onClick={device}><Settings2 size={18}/></button>
      </div>
      {snapshot.requests.length > 0 && <section className="friend-requests" aria-label="好友申请">
        <div className="friend-requests-title"><UserPlus size={14}/><span>好友申请</span><b>{snapshot.requests.length}</b></div>
        {snapshot.requests.map(request => <div className="friend-request" key={request.mailboxId}>
          <div className="friend-request-name"><span className="avatar avatar-2">{first(request.displayName)}</span><strong>{request.displayName}</strong></div>
          <p>收到一张加密申请。接受后仍需与对方核对安全码，才能聊天。</p>
          <div><button className="request-accept" onClick={() => void handleContactRequest(request.mailboxId, true)}>接受并核验</button><button className="request-reject" onClick={() => void handleContactRequest(request.mailboxId, false)}>忽略</button></div>
        </div>)}
      </section>}
      <div className="sidebar-section-title"><span>聊天</span><button className="icon-button add-button" aria-label="添加联系人" onClick={add}><Plus size={18}/></button></div>
      <div className="search-box"><Search size={16}/><input aria-label="搜索联系人" value={query} onChange={e => setQuery(e.target.value)} placeholder="搜索联系人"/>{query && <button className="search-clear" aria-label="清除搜索" onClick={() => setQuery("")}><X size={15}/></button>}</div>
      <div className="contact-list">
        {contacts.length === 0 && <div className="sidebar-empty"><div className="empty-orbit"><UsersRound size={19}/></div><strong>{query ? "没有匹配的联系人" : configured ? "添加你的第一位朋友" : "创建本机身份"}</strong><span>{configured ? "交换 PC2 地址卡后即可核验" : "无需手机号和邮箱"}</span><button className="text-button" onClick={add}><UserPlus size={15}/>{configured || preview ? "添加联系人" : "连接自建服务器"}</button></div>}
        {contacts.map((c,i) => <button className={`contact-item ${peer === c.mailboxId ? "active" : ""}`} key={c.mailboxId} onClick={() => changePeer(c.mailboxId)}>
          <span className={`avatar avatar-${i % 4}`}>{first(c.displayName)}</span><span className="contact-lines"><span className="contact-name">{c.displayName}</span><span className="contact-preview">{c.last || (c.verified ? "已核验，可以开始聊天" : "待核验设备身份")}</span></span>
          {c.unread ? <span className="unread">{c.unread}</span> : c.time > 0 && <span className="contact-time">{day(c.time) === "今天" ? clock(c.time) : day(c.time)}</span>}
        </button>)}
      </div>
      <div className="sidebar-bottom"><button className="sidebar-action" onClick={device}><span className="profile-avatar">{first(snapshot.displayName ?? "设")}</span><span className="profile-lines"><strong>{snapshot.displayName ?? "本机设备"}</strong><span>{snapshot.pending ? `${snapshot.pending} 条密文等待核验` : configured ? "独立设备身份" : "设备设置"}</span></span><ChevronDown size={16}/></button><div className="sidebar-footnote"><LockKeyhole size={13}/>本地通讯录 · 不做云同步</div></div>
    </aside>
    <main className="main-panel">
      <header className="topbar">
        <div className="conversation-title">
          <button className="icon-button mobile-back" aria-label="返回联系人列表" onClick={() => setMobileOpen(false)}><ArrowLeft size={20}/></button>
          {active ? <span className="avatar avatar-large avatar-0">{first(active.displayName)}</span> : <span className="title-icon"><MessageCircle size={20}/></span>}
          <div className="title-lines"><strong>{active?.displayName ?? "聊天空间"}</strong><span>{preview ? "仅预览 · 不联网" : offline ? "离线 · 等待重新连接" : active?.verified ? <><ShieldCheck size={14}/>端到端加密</> : active ? "等待核验" : "每台设备都是独立身份"}</span></div>
        </div>
        <div className="topbar-actions">
          {configured && <button className="toolbar-button" aria-label="刷新信箱" onClick={() => void poll(true)} disabled={refreshing}><RefreshCw size={17} className={refreshing ? "spin" : ""}/><span>刷新信箱</span></button>}
          <button className="icon-button security-action" aria-label={active && !preview ? "查看安全码" : "本机设置"} onClick={() => active && !preview ? open("verify") : device()}>{active && !preview ? <ShieldCheck size={20}/> : <Settings2 size={19}/>}</button>
        </div>
      </header>
      {active && !active.verified && <div className="security-strip"><span className="security-symbol"><ShieldAlert size={18}/></span><div><strong>核对安全码后即可聊天</strong><span>请和对方当面或通话核对全部 8 组字符。</span></div><button className="secondary-button" onClick={() => open("verify")}>核验</button></div>}
      <section className="conversation-body" ref={scroll} data-peer={peer} aria-label="聊天内容" onScroll={e => { const node=e.currentTarget; atBottom.current = node.scrollHeight - node.scrollTop - node.clientHeight < 65; }}>
        {!active ? <div className="welcome-state">
          <div className="welcome-art"><div className="art-ring ring-one"/><div className="art-ring ring-two"/><div className="art-orb"><MessageCircle size={33}/></div><span className="art-lock"><LockKeyhole size={17}/></span><span className="art-spark spark-one"/><span className="art-spark spark-two"/></div>
          <span className="eyebrow">PRIVATE CHAT · 测试版</span><h1>{configured ? "设备信箱已就绪" : "一个只属于你的聊天空间"}</h1>
          <p>{configured ? "双方添加地址卡并核对安全码后，就能发送加密消息、图片和文件。" : "连接自己的中继，和朋友交换设备地址卡。聊天记录只存本机，不需要手机号或邮箱。"}</p>
          <div className="welcome-actions"><button className="primary-button" onClick={add}>{configured ? <UserPlus size={17}/> : <Server size={17}/>}{configured ? "添加联系人" : "连接自建服务器"}</button></div>
          <div className="feature-row"><div><span className="feature-icon feature-green"><ShieldCheck size={18}/></span><span><strong>端到端加密</strong><small>核验双方设备</small></span></div><div><span className="feature-icon feature-blue"><FileLock2 size={18}/></span><span><strong>断点续传</strong><small>单文件 10 GiB</small></span></div><div><span className="feature-icon feature-lilac"><UsersRound size={18}/></span><span><strong>指定收件人</strong><small>支持多选</small></span></div></div>
          <div className="development-note"><ShieldAlert size={15}/>测试版尚未经过独立安全审计，请勿传输高敏感资料。</div>
        </div> : messages.length === 0 ? <div className="conversation-empty"><div className="large-avatar avatar-0">{first(active.displayName)}</div><h1>{active.displayName}</h1><p>{active.verified ? "设备身份已核验，发一条消息吧。" : "双方都需要添加对方的地址卡并核验。"}</p><button className="text-button" onClick={() => open("verify")}><KeyRound size={16}/>查看安全码</button></div> : <div className="message-stack">
          {hasOlder && <button className="older" onClick={() => older().catch(failed)}>查看更早的消息</button>}
          {messages.map((m, i) => <div className="message-group" key={m.seq}>
            {(!i || day(m.at) !== day(messages[i-1].at)) && <div className="conversation-meta"><span className="date-pill">{day(m.at)}</span>{preview && "演示对话，不会发送或保存"}</div>}
            <div className={`message-row ${m.mine ? "mine" : "theirs"}`}>
              {!m.mine && <span className="avatar avatar-0 message-avatar">{first(active.displayName)}</span>}
              <div className={`bubble-wrap ${m.mine ? "own-bubble-wrap" : ""}`}>
                <div className="message-bubble">{m.file ? <AttachmentCard message={m} act={act} working={working.includes(m.file.id)}/> : m.body}</div>
                <div className="message-time">{clock(m.at)}{m.mine && !m.file && (preview ? " · 演示" : m.state === "sent" ? <span title="中继已接收，尚无已读回执"><Check size={14}/>已发送</span> : m.state === "expired" ? "未送达 · 已过期" : sending.includes(m.seq) ? "发送中" : <button onClick={() => void retry(m.seq)}>未发送 · 重试</button>)}</div>
              </div>
            </div>
          </div>)}
        </div>}
      </section>
      {active && <footer className="composer-area">
        <div className="composer">
          <div className="composer-tools">
            <button className="icon-button" aria-label="发送文件" title="发送文件" disabled={!active.verified || staging} onClick={() => attachment(false)}><Paperclip size={19}/></button>
            <button className="icon-button" aria-label="发送图片" title="发送图片" disabled={!active.verified || staging} onClick={() => attachment(true)}><ImagePlus size={19}/></button>
          </div>
          <textarea aria-label="消息内容" value={draft} disabled={!active.verified} onChange={e => setDrafts(d => ({...d, [peer]:e.target.value}))} onKeyDown={e => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !matchMedia("(pointer: coarse)").matches) { e.preventDefault(); void send(); }
          }} placeholder={!active.verified ? "请先核验设备" : preview ? "试写一条演示消息" : "输入消息…"} rows={1}/>
          <button className="primary-button send-button" aria-label="发送消息" disabled={!active.verified || !draft.trim()} onClick={() => void send()}><Send size={17}/><span>发送</span></button>
        </div>
        <div className="composer-hint">{staging ? "正在选择或加密本地文件，请保持应用打开" : preview ? "浏览器预览 · 仅在此页面演示" : "记录仅存本机 · 未送达消息最多保留 7 天"}</div>
      </footer>}
    </main>
    {modal && <div className="modal-backdrop" role="presentation" onMouseDown={e => {if(e.target===e.currentTarget)open(null)}}>
      <section ref={dialogRef} className="dialog" role="dialog" aria-modal="true" aria-labelledby="dialog-title">
        <div className="dialog-head"><div className="dialog-icon">{modal === "connect" ? <Server size={19}/> : modal === "file" ? <FileLock2 size={19}/> : <KeyRound size={19}/>}</div><div><h2 id="dialog-title">{titles[modal]}</h2><p>{modal === "connect" ? "创建仅属于此设备的独立身份" : modal === "contact" ? "与对方交换设备地址卡" : modal === "verify" ? "请逐字核对，差一个字符都不要接受" : "数据只在本机和你指定的设备间传递"}</p></div><button className="icon-button dialog-close" aria-label="关闭" onClick={() => open(null)}><X size={18}/></button></div>
        {(modal === "connect" || modal === "contact") && <form className="dialog-form" onSubmit={submit} key={modal}>
          {modal === "connect" ? <>
            <label>中继 HTTPS 地址<input name="relayUrl" type="url" required defaultValue="https://" placeholder="https://chat.example.com" autoComplete="url"/></label>
            <p className="field-help">服务器只转发密文。不要输入服务器登录密码。</p><label>此设备昵称<input name="displayName" required maxLength={48} placeholder="例如：Windows 电脑"/></label><label>中继设备接入密钥<input name="enrollmentToken" type="password" required minLength={32} autoComplete="off" placeholder="由中继管理员提供"/></label><div className="inline-caution"><ShieldAlert size={15}/>每台设备独立注册；此密钥只在注册时使用。</div>
          </> : <>
            <label>对方分享的 PC2 地址卡<textarea name="invite" required rows={4} placeholder="PC2-…" autoCapitalize="none"/></label><label>本机备注（可选）<input name="nickname" maxLength={48} placeholder="例如：小林的手机"/></label><div className="inline-caution"><ShieldAlert size={15}/>添加地址卡还不够，双方还必须核对安全码。</div>
          </>}
          {error && <p className="form-error" role="alert">{error}</p>}<div className="dialog-actions">{modal === "contact" && <button type="button" className="secondary-button" onClick={async () => {try {setInvite(await call("make_invite"));} catch(e) {failed(e)}}}><Clipboard size={15}/>生成我的地址卡</button>}<button className="primary-button" disabled={busy}>{busy ? "处理中…" : modal === "connect" ? "连接并创建身份" : "添加本机联系人"}</button></div>
          {invite && <div className="generated-code"><span>仅包含公开设备身份，不含私钥或信箱令牌</span><code>{invite}</code><button type="button" className="secondary-button" onClick={() => void copy()}>复制地址卡</button></div>}
        </form>}
        {modal === "verify" && active && <form className="dialog-form" onSubmit={submit}><div className="verify-device"><strong>{active.displayName}</strong><span>{active.verified ? "本机已确认此设备" : "未核验，不要向对方发送内容"}</span></div><div className="safety-code" aria-label="需要人工核对的安全码">{active.code.split(" ").map((chunk,i)=><span key={i}>{chunk}</span>)}</div><p className="field-help">安全码由双方的公开设备密钥与中继地址生成。请双方独立查看，再通过另一个可信渠道核对。</p>{active.verified ? <div className="inline-caution"><ShieldCheck size={15}/>已核验。若设备密钥变化，请重新核对；密钥轮换暂不支持。</div> : <label><span className="checkbox-row"><input type="checkbox" required/>我已与对方逐字核对全部安全码，并确认完全一致</span></label>}{error && <p className="form-error">{error}</p>}<div className="dialog-actions"><button type="button" className="secondary-button" onClick={() => {void navigator.clipboard?.writeText(active.code).then(()=>setNotice("安全码已复制"),()=>setNotice("复制失败，请手动选择"))}}><Clipboard size={15}/>复制安全码</button><button className="primary-button" disabled={busy || active.verified}>{busy ? "正在核验…" : active.verified ? "已核验" : "确认并允许加密通信"}</button></div></form>}
        {modal === "file" && <div className="dialog-form"><p className="field-help">上传一份加密副本，仅发送给你勾选的设备。收件人各自接收；全部完成后中继副本删除。</p><div className="recipient-list">{snapshot.contacts.filter(c=>c.verified).map(c=><label className="recipient-row" key={c.mailboxId}><input type="checkbox" checked={targets.includes(c.mailboxId)} onChange={e=>setTargets(t=>e.target.checked?[...t,c.mailboxId]:t.filter(id=>id!==c.mailboxId))}/><span className="avatar avatar-0">{first(c.displayName)}</span><span><strong>{c.displayName}</strong><small>已核验的设备</small></span></label>)}</div>{snapshot.contacts.filter(c=>!c.verified).length>0 && <p className="field-help">未核验联系人无法接收附件，请先完成安全码核验。</p>}<div className="inline-caution"><FileLock2 size={15}/>每个文件最多 10 GiB；只有密文上传到中继。</div><div className="dialog-actions"><button className="secondary-button" onClick={() => open(null)}>取消</button><button className="primary-button" disabled={!targets.length || staging} onClick={() => void pick()}>{staging ? "加密中…" : image ? "选择图片" : "选择文件并加密"}</button></div></div>}
        {modal === "revoke" && removal && <form className="dialog-form" onSubmit={submit}><div className="inline-caution"><ShieldAlert size={18}/>撤销后，所有尚未完成的收件人都将无法再下载服务器上的密文。已经保存到收件人设备的副本无法远程删除。</div>{error && <p className="form-error">{error}</p>}<div className="dialog-actions"><button type="button" className="secondary-button" onClick={() => open(null)}>保留文件</button><button className="danger-button" disabled={busy}>{busy ? "撤销中…" : "立即撤销并删除中继副本"}</button></div></form>}
        {modal === "device" && <div className="dialog-form device-details"><div className="device-identity"><span className="profile-avatar large-profile">{first(snapshot.displayName ?? "设")}</span><span><strong>{snapshot.displayName ?? "本机设备"}</strong><small>{configured ? "本机唯一身份 · 不做云同步" : "未连接中继"}</small></span></div><div className="detail-row"><span>中继地址</span><code>{snapshot.relayUrl ?? "尚未设置"}</code></div><div className="detail-row"><span>设备邮箱 ID</span><code>{snapshot.mailboxId ?? "尚未创建"}</code></div><div className="device-local-note"><LockKeyhole size={16}/><span>记录和凭证仅存应用私有目录 SQLite，按要求不另行加密。请保护系统账户；卸载或丢失设备会导致密钥和聊天记录无法恢复。</span></div>{error && <p className="form-error">{error}</p>}<div className="dialog-actions"><button className="secondary-button" onClick={() => open(null)}>关闭</button><button className="primary-button" onClick={add}><UserPlus size={15}/>添加联系人</button></div></div>}
        {modal === "image" && <div className="image-viewer"><img src={picture} alt="已完成身份认证的本地图片"/></div>}
      </section>
    </div>}
    {error && !modal && <div className="error-toast" role="alert"><ShieldAlert size={17}/><span>{error}</span><button aria-label="关闭错误提示" onClick={() => setError("")}><X size={15}/></button></div>}
    {notice && <div className="toast"><Check size={15}/><span>{notice}</span></div>}
    {preview && <div className="preview-ribbon"><span/>交互预览</div>}
  </div>;
}
export default App;
