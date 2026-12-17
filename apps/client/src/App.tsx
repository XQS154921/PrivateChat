import { useCallback, useEffect, useEffectEvent, useRef, useState, type FormEvent } from "react";
import { onBackButtonPress } from "@tauri-apps/api/app";
import { ArrowLeft, Check, ChevronRight, Palette, Clipboard, KeyRound, LockKeyhole, MessageCircle, MessageSquareMore, RefreshCw, Server, Settings2, ShieldAlert, ShieldCheck, UserPlus, X } from "lucide-react";
import type { Action } from "./AttachmentCard";
import { AttachmentDialog, type AttachmentDialogHandle, type AttachmentMode } from "./AttachmentDialog";
import { Conversation } from "./Conversation";
import { InboxSidebar, type InboxView } from "./InboxSidebar";
import { MessageComposer } from "./MessageComposer";
import { PluginCenter, type PluginEntry, type PluginHandle } from "./plugins/PluginCenter";
import { editDraft, type DraftAction } from "./plugins/registry";
import { useAppPresence, useInboxPolling } from "./useInboxPolling";
import { call, empty, friendly, preview, type FileView, type Snapshot } from "./api";
import { avatarTone, initial as first } from "./avatar";
import { demoSnapshot, demoThreads } from "./demo";
import { version } from "../package.json";
import { useAppearance } from "./appearance/preferences";
import { AppearancePanel } from "./appearance/AppearancePanel";
import "./styles.css";
import "./appearance/appearance.css";

const titles = { connect: "连接自建服务器", contact: "添加联系人", device: "本机设备", appearance: "个性化", verify: "核验设备身份", revoke: "撤销文件", image: "查看图片" };
type Modal = keyof typeof titles;

function App() {
  const [snapshot, setSnapshot] = useState(preview ? demoSnapshot : empty);
  const [loading, setLoading] = useState(!preview);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const appearance = useAppearance();
  const [modal, setModal] = useState<Modal | null>(null);
  const [peer, setPeer] = useState(preview ? demoSnapshot.contacts[0].mailboxId : "");
  const [query, setQuery] = useState("");
  const [view, setView] = useState<InboxView>("messages");
  const [busy, setBusy] = useState(false);
  const [invite, setInvite] = useState("");
  const [mobileOpen, setMobileOpen] = useState(false);
  const [drafts, setDrafts] = useState<Record<string,string>>({});
  const [demoMessages, setDemoMessages] = useState(demoThreads);
  const [jumps, setJumps] = useState<Record<string, number>>({});
  const [sending, setSending] = useState<number[]>([]);
  const [working, setWorking] = useState<string[]>([]);
  const [attachmentMode, setAttachmentMode] = useState<AttachmentMode | null>(null);
  const [pluginEntry, setPluginEntry] = useState<PluginEntry | null>(null);
  const pluginCenter = useRef<PluginHandle>(null);
  const composerInput = useRef<HTMLTextAreaElement>(null);
  const [picture, setPicture] = useState("");
  const [removal, setRemoval] = useState<FileView | null>(null);
  const [revision, setRevision] = useState(0);
  const { visible, foreground } = useAppPresence();
  const dialogRef = useRef<HTMLElement>(null);
  const attachmentDialog = useRef<AttachmentDialogHandle>(null);
  const queued = useRef(false);
  const snapshotRequest = useRef(0);
  const active = snapshot.contacts.find(c => c.mailboxId === peer);
  const draft = drafts[peer] ?? "";
  const configured = !!snapshot.mailboxId;
  const open = (next: Modal | null) => {
    setError("");
    setModal(next);
    if (next !== "appearance") appearance.discard();
    if (next !== "image") setPicture("");
    if (next === "contact" || next === null) setInvite("");
  };
  const dismissModal = () => open(modal === "appearance" ? "device" : null);
  const failed = useCallback((e: unknown) => setError(friendly(e)), []);
  const requestJump = (id: string) =>
    setJumps(values => ({ ...values, [id]: (values[id] ?? 0) + 1 }));
  const changePeer = (id: string) => {
    if (id !== peer) setPeer(id);
    else requestJump(id);
    setMobileOpen(true);
  };
  function returnToList() {
    setMobileOpen(false);
  }
  function selectView(next: InboxView) {
    if (next !== view) setQuery("");
    setView(next);
    returnToList();
  }

  const canNavigateBack = !!(pluginEntry || attachmentMode || modal || mobileOpen || query || view !== "messages");
  const navigateBack = useEffectEvent(() => {
    if (pluginEntry) pluginCenter.current?.back();
    else if (attachmentMode) attachmentDialog.current?.close();
    else if (modal) dismissModal();
    else if (mobileOpen) returnToList();
    else if (query) setQuery("");
    else if (view !== "messages") selectView("messages");
  });

  useEffect(() => {
    // At the root, release the Android callback so the system handles back normally.
    if (!canNavigateBack || preview || !/Android/i.test(navigator.userAgent)) return;
    let active = true;
    const listener = onBackButtonPress(() => {
      if (active) navigateBack();
    });
    listener.catch(failed);
    return () => {
      active = false;
      void listener.then(handle => handle.unregister()).catch(failed);
    };
  }, [canNavigateBack, failed]);

  const refresh = useCallback(async (updateHistory = true) => {
    if (preview) return;
    const n = ++snapshotRequest.current;
    const value = await call<Snapshot>("get_snapshot");
    if (updateHistory) setRevision(r => r + 1);
    if (n !== snapshotRequest.current) return;
    setSnapshot(value);
    setPeer(prev => prev || value.contacts[0]?.mailboxId || "");
  }, []);
  const refreshUnread = useCallback(() => refresh(false), [refresh]);
  const { offline, refreshing, refreshInbox } = useInboxPolling(configured, visible, refresh, setNotice, failed);
  useEffect(() => { refresh().catch(failed).finally(() => setLoading(false)); }, [refresh, failed]);
  useEffect(() => {
    if (!working.length) return;
    const timer = window.setInterval(() => setRevision(v => v + 1), 750);
    return () => clearInterval(timer);
  }, [working]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(""), 3000);
    return () => clearTimeout(timer);
  }, [notice]);
  useEffect(() => {
    if (!modal) return;
    const dialog = dialogRef.current!;
    const last = document.activeElement as HTMLElement;
    const controls = () => [...dialog.querySelectorAll<HTMLElement>("button:enabled,input:enabled:not([hidden]),textarea:enabled")];
    controls()[0]?.focus();
    function key(e: KeyboardEvent) {
      if (e.key === "Escape") dismissModal();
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
      if (modal === "verify") void refreshInbox();
    } catch (e) { failed(e); } finally { setBusy(false); }
  }
  async function retry(seq: number) {
    setSending(prev => [...prev, seq]);
    try { await call("send_text", { seq }); }
    catch (e) { failed(e); }
    finally { setSending(prev => prev.filter(id => id !== seq)); await refresh().catch(failed); }
  }
  function applyPluginAction(action: DraftAction) {
    const input = composerInput.current;
    if (!active?.verified || !input || pluginEntry !== "tools") return;
    const { text, caret } = editDraft(action, draft, input.selectionStart, input.selectionEnd);
    setDrafts(current => ({ ...current, [peer]: text }));
    setPluginEntry(null);
    requestAnimationFrame(() => {
      if (input.isConnected && input.value === text) {
        input.focus({ preventScroll: true });
        input.setSelectionRange(caret, caret);
      }
    });
  }

  async function send() {
    if (!active?.verified || !draft.trim() || queued.current) return;
    queued.current = true;
    setError("");
    try {
      if (preview) {
        requestJump(peer);
        const at = Math.floor(Date.now() / 1000);
        setDemoMessages(current => {
          const messages = current[peer] ?? [];
          return { ...current, [peer]: [...messages, {
            seq: (messages.at(-1)?.seq ?? 0) + 1, mine: true, at, body: draft, state: "demo", file: null,
          }] };
        });
        setSnapshot(current => ({ ...current, contacts: current.contacts.map(contact =>
          contact.mailboxId === peer ? { ...contact, last: draft, time: at } : contact
        ) }));
      } else {
        const seq = await call<number>("queue_text", { peer, text: draft });
        requestJump(peer);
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
  function queueAttachment(id: string) {
    requestJump(peer);
    void refresh().catch(failed);
    void transfer(id);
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
  return <div className={`app-shell${mobileOpen ? " mobile-chat-open" : ""}`}>
    <InboxSidebar snapshot={snapshot} peer={peer} query={query} view={view} offline={offline}
      onSelectView={selectView} onSearch={setQuery} onOpenChat={changePeer} avatar={appearance.value.avatar} onDevice={() => open("device")} onServer={device} onAdd={add} onPlugins={() => setPluginEntry("manage")}
      onRequest={(id, accept) => void handleContactRequest(id, accept)}/>
    <main className="main-panel">
      <header className="topbar">
        <div className="conversation-title">
          <button className="icon-button mobile-back" aria-label="返回联系人列表" onClick={returnToList}>
            <ArrowLeft size={22} aria-hidden="true"/>
          </button>
          {active ? <span className={`avatar avatar-large ${avatarTone(active.mailboxId)}`} aria-hidden="true">{first(active.displayName)}</span> :
            <span className="title-icon"><MessageSquareMore size={23} aria-hidden="true"/></span>}
          <div className="title-lines">
            <h2>{active?.displayName ?? "聊天空间"}</h2>
            <span>
              {preview ? "本地预览" : offline ? "中继离线 · 正在重连" :
                active?.verified ? <><ShieldCheck size={14} aria-hidden="true"/>端到端加密</> :
                active ? "设备待核验" : "Private Chat"}
            </span>
          </div>
        </div>
        <div className="topbar-actions">
          {configured && <button className="icon-button toolbar-button" aria-label="刷新信箱" title="刷新信箱"
            onClick={() => void refreshInbox()} disabled={refreshing}><RefreshCw size={19} className={refreshing ? "spin" : ""} aria-hidden="true"/></button>}
          <button className="icon-button security-action" aria-label={active && !preview ? "查看安全码" : "本机设置"}
            title={active && !preview ? "查看安全码" : "本机设置"} onClick={() => active && !preview ? open("verify") : device()}>
            {active && !preview ? <ShieldCheck size={21} aria-hidden="true"/> : <Settings2 size={21} aria-hidden="true"/>}
          </button>
        </div>
      </header>
      {active && !active.verified && <div className="security-strip">
        <ShieldAlert size={21} aria-hidden="true"/>
        <div><strong>核对安全码后即可聊天</strong><span>请和对方当面或通话核对全部 8 组字符。</span></div>
        <button className="secondary-button" onClick={() => open("verify")}>核验</button>
      </div>}
      {active ? <Conversation key={peer} active={active} revision={revision}
        localName={snapshot.displayName ?? "我"} avatar={appearance.value.avatar} foreground={foreground && !modal && !attachmentMode && !pluginEntry}
        jump={jumps[peer] ?? 0} demoMessages={demoMessages[peer] ?? []}
        working={working} sending={sending} act={act} retry={retry} verify={() => open("verify")}
        refreshUnread={refreshUnread} failed={failed}/> :
        <section className="conversation-body" aria-label="聊天内容">
          <div className="welcome-state">
            <div className="welcome-art" aria-hidden="true"><MessageSquareMore size={40}/><span><LockKeyhole size={18}/></span></div>
            <h2>{configured ? "开始和朋友聊天" : "连接你的私密聊天空间"}</h2>
            <p>{configured ? "从左侧打开一个会话，或交换地址卡添加联系人。" : "连接自己的中继，和朋友交换设备地址卡。聊天记录只保存在本机。"}</p>
            <button className="primary-button" onClick={add}>
              {configured ? <UserPlus size={17} aria-hidden="true"/> : <Server size={17} aria-hidden="true"/>}
              {configured ? "添加联系人" : "连接自建服务器"}
            </button>
            <small>测试版尚未经过独立安全审计，请勿传输高敏感资料。</small>
          </div>
        </section>}
      {active && <MessageComposer ref={composerInput} draft={draft} verified={active.verified} onTools={() => setPluginEntry("tools")}
        onChange={value => setDrafts(current => ({ ...current, [peer]: value }))}
        onSend={() => void send()} onAttach={image => setAttachmentMode(image ? "image" : "file")}/>}
    </main>
    {pluginEntry && <PluginCenter ref={pluginCenter} entry={pluginEntry}
      onAction={applyPluginAction} onClose={() => setPluginEntry(null)}/>}
    {attachmentMode && <AttachmentDialog ref={attachmentDialog} mode={attachmentMode} peer={peer} contacts={snapshot.contacts}
      onClose={() => setAttachmentMode(null)} onEnqueued={queueAttachment}/>}
    {modal && <div className="modal-backdrop" role="presentation" onMouseDown={e => {if(e.target===e.currentTarget)dismissModal()}}>
      <section key={modal} ref={dialogRef} className={modal === "appearance" ? "dialog appearance-dialog" : "dialog"} role="dialog" aria-modal="true" aria-labelledby="dialog-title">
        <div className="dialog-head">
          <div className="dialog-icon">
            {modal === "appearance" ? <Palette size={19}/> : modal === "connect" ? <Server size={19}/> : <KeyRound size={19}/>}
          </div>
          <div>
            <h2 id="dialog-title">{titles[modal]}</h2>
            <p>{modal === "appearance" ? "头像和外观仅本机可见" :
              modal === "connect" ? "创建仅属于此设备的独立身份" :
              modal === "contact" ? "与对方交换设备地址卡" :
              modal === "verify" ? "请逐字核对，差一个字符都不要接受" : "数据只在本机和你指定的设备间传递"}</p>
          </div>
          <button className="icon-button dialog-close" aria-label="关闭" onClick={dismissModal}><X size={18}/></button>
        </div>
        {modal === "appearance" && <AppearancePanel name={snapshot.displayName ?? "设"} preferences={appearance} onClose={dismissModal}/>}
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
        {modal === "revoke" && removal && <form className="dialog-form" onSubmit={submit}><div className="inline-caution"><ShieldAlert size={18}/>撤销后，所有尚未完成的收件人都将无法再下载服务器上的密文。已经保存到收件人设备的副本无法远程删除。</div>{error && <p className="form-error">{error}</p>}<div className="dialog-actions"><button type="button" className="secondary-button" onClick={() => open(null)}>保留文件</button><button className="danger-button" disabled={busy}>{busy ? "撤销中…" : "立即撤销并删除中继副本"}</button></div></form>}
        {modal === "device" && <div className="dialog-form device-details">
          <div className="device-identity">
            <span className="profile-avatar large-profile">
              {appearance.value.avatar ? <img src={appearance.value.avatar} alt="我的头像"/> : first(snapshot.displayName ?? "设")}
            </span>
            <span>
              <strong>{snapshot.displayName ?? "本机设备"}</strong>
              <small>{configured ? "本机唯一身份 · 不做云同步" : "未连接中继"}</small>
            </span>
          </div>
          <button className="appearance-entry" onClick={() => open("appearance")}>
            <Palette size={20}/><span>个性化<small>头像、外观、主题色与聊天背景</small></span><ChevronRight size={18}/>
          </button>
          <div className="detail-row"><span>客户端版本</span><code>{version}</code></div>
          <div className="detail-row"><span>中继地址</span><code>{snapshot.relayUrl ?? "尚未设置"}</code></div>
          <div className="detail-row"><span>设备邮箱 ID</span><code>{snapshot.mailboxId ?? "尚未创建"}</code></div>
          <div className="device-local-note">
            <LockKeyhole size={16}/>
            <span>记录和凭证仅存应用私有目录 SQLite，按要求不另行加密。请保护系统账户；卸载或丢失设备会导致密钥和聊天记录无法恢复。</span>
          </div>
          {error && <p className="form-error" role="alert">{error}</p>}
          <div className="dialog-actions">
            <button className="secondary-button" onClick={() => open(null)}>关闭</button>
            <button className="primary-button" onClick={add}>
              {configured || preview ? <><UserPlus size={15}/>添加联系人</> : <><Server size={15}/>连接服务器</>}
            </button>
          </div>
        </div>}
        {modal === "image" && <div className="image-viewer"><img src={picture} alt="已完成身份认证的本地图片"/></div>}
      </section>
    </div>}
    {error && !modal && <div className="error-toast" role="alert"><ShieldAlert size={17}/><span>{error}</span><button aria-label="关闭错误提示" onClick={() => setError("")}><X size={15}/></button></div>}
    {notice && <div className="toast" role="status"><Check size={15}/><span>{notice}</span></div>}
  </div>;
}
export default App;
