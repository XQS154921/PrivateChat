import { useCallback, useEffect, useEffectEvent, useRef, useState, type FormEvent } from "react";
import { onBackButtonPress } from "@tauri-apps/api/app";
import { ArrowLeft, Check, Ellipsis, Pencil, UserRound, Search, Palette, Clipboard, Pin, PinOff, KeyRound, LockKeyhole, MessageCircle, MessageSquareMore, RefreshCw, Server, Settings2, ShieldAlert, ShieldCheck, Trash2, UserPlus, UsersRound, X } from "lucide-react";
import { canPreview, type Action } from "./AttachmentCard";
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
import { Settings } from "./Settings";
import { ChatTools, useChatExport } from "./ChatTools";
import { Profile } from "./Profile";
import { PictureViewer, type Gallery } from "./Picture";
import { useMembers, type ServerMember } from "./Members";
import { useAppearance } from "./appearance/preferences";
import { peerDecoration } from "./appearance/peerDecoration";
import { applyPack, readPack } from "./appearance/skins";
import { AppearancePanel } from "./appearance/AppearancePanel";
import "./styles.css";
import "./appearance/appearance.css";
import "./settings.css";
import "./conversationTools.css";
import { AssistantWindow } from "./AssistantWindow";
import { ServerAdmin } from "./ServerAdmin";
import { ContactRemarkEditor } from "./ContactRemarkEditor";
import { remarkFor, useContactRemarks } from "./contactRemarks";
import "./mobile.css";
import "./contactRemarks.css";
import "./chat.css";
import { GroupForm, GroupManager } from "./GroupForm";

const titles = { manageGroup:"群管理", group: "发起群聊", removeContact: "删除联系人", ai: "AI 对话", admin: "服务器管理", connect: "连接自建服务器", contact: "添加联系人", device: "设置", profile: "个人资料", appearance: "个性化", revoke: "撤销文件", image: "查看图片" };
type Modal = keyof typeof titles;
const noMessages: typeof demoThreads[string] = [];

function App() {
  const [aiEnabled, setAIEnabled] = useState(false);
  const [snapshot, setSnapshot] = useState(preview ? demoSnapshot : empty);
  const [loading, setLoading] = useState(!preview);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const appearance = useAppearance();
  useEffect(()=>{
    if(!preview && snapshot.mailboxId) {
      void call("set_look",{mailbox:snapshot.mailboxId,look:appearance.shared}).catch(()=>setNotice("装扮没有同步到发送端"));
    }
  },[snapshot.mailboxId,appearance.shared]);
  const historyExport = useChatExport();
  const [toolsOpen, setToolsOpen] = useState(false);
  const toolsRef = useRef<HTMLElement>(null);
  const [modal, setModal] = useState<Modal | null>(null);
  const [peer, setPeer] = useState(preview ? demoSnapshot.contacts[0].mailboxId : "");
  const [query, setQuery] = useState("");
  const [view, setView] = useState<InboxView>("messages");
  const [busy, setBusy] = useState(false);
  const [invite, setInvite] = useState("");
  const [mobileOpen, setMobileOpen] = useState(false);
  const [remarkOpen, setRemarkOpen] = useState(false);
  const { remarks, setRemark, clearRemark } = useContactRemarks(snapshot.mailboxId);
  const menuRef = useRef<{ back: () => boolean } | null>(null);
  const [quotes, setQuotes] = useState<Record<string,string>>({});
  const quote = quotes[peer] ?? "";
  const [drafts, setDrafts] = useState<Record<string,string>>({});
  const [demoMessages, setDemoMessages] = useState(demoThreads);
  const [jumps, setJumps] = useState<Record<string, number>>({});
  const [sending, setSending] = useState<number[]>([]);
  const [working, setWorking] = useState<string[]>([]);
  const [attachmentMode, setAttachmentMode] = useState<AttachmentMode | null>(null);
  const [pluginEntry, setPluginEntry] = useState<PluginEntry | null>(null);
  const pluginCenter = useRef<PluginHandle>(null);
  const composerInput = useRef<HTMLTextAreaElement>(null);
  const [appearancePart,setAppearancePart] = useState<"skin"|"bubble"|"theme">("skin");
  const [picture, setPicture] = useState<Gallery | null>(null);
  const [removal, setRemoval] = useState<FileView | null>(null);
  const [revision, setRevision] = useState(0);
  const { visible, foreground } = useAppPresence();
  const dialogRef = useRef<HTMLElement>(null);
  const attachmentDialog = useRef<AttachmentDialogHandle>(null);
  const queued = useRef(false);
  const snapshotRequest = useRef(0);
  const active = snapshot.contacts.find(c => c.mailboxId === peer);
  const decoration = peerDecoration(appearance.value.showLooks ? active?.look : null);
  const activeRemark = active ? remarkFor(remarks, active.mailboxId) : "";
  const activeName = active ? activeRemark || active.displayName : "聊天空间";
  const pinKey = "chat.pins." + (snapshot.mailboxId || "preview");
  const [pins, setPins] = useState<string[]>([]);
  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(pinKey) || "[]");
      setPins(Array.isArray(saved) ? saved.filter(id => typeof id === "string") : []);
    } catch { setPins([]); }
  }, [pinKey]);
  const pinned = pins.includes(peer);
  function togglePin() {
    const next = pinned ? pins.filter(id => id !== peer) : [peer, ...pins];
    try { localStorage.setItem(pinKey, JSON.stringify(next)); }
    catch { setNotice("无法保存置顶设置"); return; }
    setPins(next);
    setNotice(pinned ? "已取消置顶" : "会话已置顶");
  }
  const draft = drafts[peer] ?? "";
  const configured = !!snapshot.mailboxId;
  const directory = useMembers(configured && visible, view === "contacts" || modal === "group" || modal === "manageGroup", snapshot.displayName);
  const fromSettings = useRef(false);
  const open = (next: Modal | null) => {
    setError("");
    setRemarkOpen(false);
    fromSettings.current = modal === "device";
    setModal(next);
    if (next !== "appearance") appearance.discard();
    if (next !== "image") setPicture(null);
    if (next === "contact" || next === null) setInvite("");
  };
  const dismissModal = () => {
    if (!modal && toolsOpen) { setToolsOpen(false); return; }
    const goToSettings = modal === "admin" || modal === "ai" || modal === "profile" || modal === "appearance" || (modal === "connect" && fromSettings.current);
    open(goToSettings ? "device" : null);
  };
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

  const canNavigateBack = !!(pluginEntry || attachmentMode || modal || toolsOpen || remarkOpen || mobileOpen || query || view !== "messages");
  const navigateBack = useEffectEvent(() => {
    if (pluginEntry) pluginCenter.current?.back();
    else if (attachmentMode) attachmentDialog.current?.close();
    else if (modal || toolsOpen) dismissModal();
    else if (remarkOpen) setRemarkOpen(false);
    else if (menuRef.current?.back()) return;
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
  const previousChat=useRef("");
  useEffect(()=>{
    const previous=previousChat.current;
    previousChat.current=active?.mailboxId ?? "";
    if (peer!==previous || !peer.startsWith("group:") || active || loading) return;
    attachmentDialog.current?.close();
    setAttachmentMode(null);
    setToolsOpen(false);
    setModal(null);
    setMobileOpen(false);
    setPeer(snapshot.contacts[0]?.mailboxId || "");
    setNotice("群聊已关闭或你已被移出群聊");
  },[active,loading,peer,snapshot.contacts]);
  const refreshUnread = useCallback(() => refresh(false), [refresh]);
  const { offline, refreshing, refreshInbox } = useInboxPolling(configured, visible, refresh, setNotice, failed);
  useEffect(() => { refresh().catch(failed).finally(() => setLoading(false)); }, [refresh, failed]);
  useEffect(() => {
    if (!working.length || !visible) return;
    const timer = window.setInterval(() => setRevision(v => v + 1), 400);
    return () => clearInterval(timer);
  }, [working, visible]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(""), 3000);
    return () => clearTimeout(timer);
  }, [notice]);
  useEffect(() => { setRemarkOpen(false); }, [peer]);
  useEffect(() => {
    if ((!modal && !toolsOpen) || pluginEntry) return;
    const dialog = modal ? dialogRef.current : toolsRef.current;
    if (!dialog) return;
    const last = document.activeElement as HTMLElement;
    const controls = () => [...dialog.querySelectorAll<HTMLElement>("button:enabled,input:enabled:not([hidden]),textarea:enabled,select:enabled,a[href],summary")].filter(el => el.getClientRects().length);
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
  }, [modal, pluginEntry, toolsOpen]);
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    const form = Object.fromEntries(new FormData(e.currentTarget));
    setBusy(true); setError("");
    try {
      if (modal === "removeContact" && active) {
        if (!preview) await call("remove_contact", { peer });
        ++snapshotRequest.current;
        setSnapshot(current => ({ ...current, contacts: current.contacts.filter(c => c.mailboxId !== peer) }));
        if (pinned) {
          const remaining = pins.filter(id => id !== peer);
          setPins(remaining);
          try { localStorage.setItem(pinKey, JSON.stringify(remaining)); }
          catch { setError("未能清除本机置顶记录"); }
        }
        setPeer(snapshot.contacts.find(c => c.mailboxId !== peer)?.mailboxId ?? "");
        setQuotes(current => ({ ...current, [peer]: "" }));
        setDrafts(current => ({ ...current, [peer]: "" }));
        setToolsOpen(false);
        returnToList();
        open(null);
        setNotice(clearRemark(peer) ? active.members?.length ? "已停止接收群消息" : "已删除联系人" : "已删除联系人，未能清除本机备注");
        await refresh();
        return;
      }
      if (modal === "connect") {
        await call("enroll_device", form);
        if (configured) { location.reload(); return; }
      }
      if (modal === "contact") { const id = await call<string>("add_contact", form); changePeer(id); setQuery(""); setNotice("请等对方接受好友申请后再发送，提前发送可能丢失"); }
      if (modal === "revoke" && removal) await call("revoke", { id: removal.id });
      await refresh(); open(null);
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
    if (!active || !input || pluginEntry !== "tools") return;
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
    if (!active || !draft.trim() || queued.current) return;
    const text = quote ? "> " + quote + "\n" + draft : draft;
    queued.current = true;
    setError("");
    try {
      if (preview) {
        requestJump(peer);
        const at = Math.floor(Date.now() / 1000);
        setDemoMessages(current => {
          const messages = current[peer] ?? [];
          return { ...current, [peer]: [...messages, {
            seq: (messages.at(-1)?.seq ?? 0) + 1, mine: true, at, body: text, state: "demo", file: null,
          }] };
        });
        setSnapshot(current => ({ ...current, contacts: current.contacts.map(contact =>
          contact.mailboxId === peer ? { ...contact, last: text, time: at } : contact
        ) }));
      } else {
        const seq = await call<number>("queue_text", { peer, text });
        requestJump(peer);
        void retry(seq); void refresh().catch(failed);
      }
      setQuotes(q => ({...q, [peer]: ""}));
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
  async function act(action: Action, file: FileView, gallery: import("./api").Message[] = []) {
    if (preview) { setNotice("演示附件不会下载或上传"); return; }
    setError("");
    if (action === "revoke") { setRemoval(file); open("revoke"); return; }
    if (action === "transfer") { await transfer(file.id); return; }
    try {
      if (action === "install_pack") {
        const item=readPack(await call<string>("read_pack",{id:file.id}));
        setAppearancePart(item.kind);
        appearance.update(applyPack(item,appearance.value.packs));
        open("appearance");
        return;
      }
      if (action === "preview_image") { setPicture({ id: file.id, ids: gallery.filter(canPreview).map(m => m.file!.id) }); open("image"); }
      if (action === "pause") { await call(action, { id: file.id }); setNotice("正在暂停，保留已完成的分块"); }
      if (action === "export_file" && await call<boolean>(action, { id: file.id })) setNotice("已另存到所选位置");
    } catch (e) { failed(e); }
  }
  const device = () => open("device");
  async function saveProfile(displayName: string, avatar: string) {
    if (displayName !== snapshot.displayName) {
      if (preview) setSnapshot(current => ({ ...current, displayName }));
      else {
        await call("update_profile", { displayName });
        await refresh(false);
      }
    }
    if (avatar !== appearance.value.avatar) appearance.saveAvatar(avatar);
    open("device");
    setNotice("个人资料已保存");
  }
  const add = () => open(configured || preview ? "contact" : "device");
  const copy = async () => {
    try { await navigator.clipboard.writeText(invite); setNotice("已复制我的地址卡"); }
    catch { setNotice("请长按或选中地址卡手动复制"); }
  };
  async function addMember(member: ServerMember) {
    if (busy) return;
    setBusy(true);
    try {
      const id = await call<string>("add_contact", { invite: member.invite, nickname: "" });
      await refresh();
      setQuery("");
      changePeer(id);
      setNotice("请等对方接受好友申请后再发送，提前发送可能丢失");
    } catch (e) { failed(e); }
    finally { setBusy(false); }
  }
  async function createGroup(title: string, ids: string[]) {
    setBusy(true);
    setError("");
    try {
      const [id, seq] = await call<[string,number]>("create_group", { title, ids });
      open(null);
      setQuery("");
      selectView("messages");
      changePeer(id);
      void retry(seq);
      await refresh();
    } catch (e) { failed(e); } finally { setBusy(false); }
  }
  async function handleContactRequest(peerId: string, accept: boolean) {
    try {
      if (peerId.startsWith("group:")) {
        await call("respond_group", { id: peerId, accept });
        await refresh();
        if (accept) { changePeer(peerId); setNotice("已加入群聊"); }
        return;
      }
      await call(accept ? "accept_contact_request" : "reject_contact_request", { peer: peerId });
      await refresh();
      if (accept) { changePeer(peerId); setNotice("已接受好友申请，可以聊天了"); }
    } catch (e) { failed(e); }
  }
  if (loading) return <main className="loading-screen"><MessageCircle size={22} />正在打开本机空间…</main>;
  return <div className={`app-shell${mobileOpen ? " mobile-chat-open" : ""}`}
    onContextMenu={e => {
      if (!(e.target instanceof Element && e.target.closest('input, textarea, [contenteditable="true"]'))) e.preventDefault();
    }}>
    <InboxSidebar drafts={drafts} pins={pins} directory={directory} busy={busy} onAddMember={addMember} snapshot={snapshot} peer={peer} query={query} view={view}
      onSelectView={selectView} onSearch={setQuery} onOpenChat={changePeer}
      onContactTools={id => { changePeer(id); setError(""); setToolsOpen(true); }} avatar={appearance.value.avatar} onDevice={device} onAdd={add} onGroup={() => open("group")} onPlugins={() => setPluginEntry("manage")}
      onRequest={(id, accept) => void handleContactRequest(id, accept)} remarks={remarks}/>
    <main className="main-panel" {...decoration}>
      <header className="topbar">
        <div className="conversation-title">
          <button className="icon-button mobile-back" aria-label="返回联系人列表" onClick={returnToList}>
            <ArrowLeft size={22} aria-hidden="true"/>
          </button>
          {active ? <span className={`avatar avatar-large ${avatarTone(active.mailboxId)}`} aria-hidden="true">{first(activeName)}</span> :
            <span className="title-icon"><MessageSquareMore size={23} aria-hidden="true"/></span>}
          <div className="title-lines">
            <div className="title-name-row">
              <h2 title={active ? activeName : undefined}>{activeName}</h2>
              {active && <button type="button" className="remark-toggle"
                aria-label={activeRemark ? `编辑对「${active.displayName}」的本机备注` : `为「${active.displayName}」添加本机备注`}
                aria-expanded={remarkOpen} aria-controls={remarkOpen ? "contact-remark-editor" : undefined}
                title={activeRemark ? "编辑本机备注" : "添加本机备注"}
                onClick={() => setRemarkOpen(open => !open)}>
                <Pencil size={13} aria-hidden="true"/><span>{activeRemark ? "编辑备注" : "添加备注"}</span>
              </button>}
            </div>
            {active && activeRemark && <span className="title-original" title={`原名：${active.displayName}`}>原名：{active.displayName}</span>}
            <span>
              {preview ? "本地预览" : offline ? "中继离线 · 正在重连" :
                active ? <><ShieldCheck size={14} aria-hidden="true"/>{active.members?.length ? "群聊 · " + active.members.length + " 人 · " : ""}端到端加密</> :
                "Private Chat"}
            </span>
          </div>
        </div>
        <div className="topbar-actions">
          {!!active?.members?.length && <button className="icon-button group-open" title="群管理" aria-label="群管理" onClick={()=>open("manageGroup")}><UsersRound size={20}/>{!!active.pendingMembers?.length && <i/>}</button>}
          {configured && !active?.members?.length && <button className="icon-button toolbar-button" aria-label="刷新信箱" title="刷新信箱"
            onClick={() => void refreshInbox()} disabled={refreshing}><RefreshCw size={19} className={refreshing ? "spin" : ""} aria-hidden="true"/></button>}
          <button className="icon-button pin-action" aria-pressed={active ? pinned : undefined} aria-label={active ? pinned ? "取消置顶" : "置顶聊天" : "本机设置"}
            title={active ? pinned ? "取消置顶" : "置顶聊天" : "本机设置"} onClick={active ? togglePin : device}>
            {active ? pinned ? <PinOff size={19}/> : <Pin size={19}/> : <Settings2 size={21}/>}
          </button>
          {active && <button className="icon-button chat-more" aria-label="更多聊天功能" title="查找聊天记录、文件、导出和删除联系人"
            onClick={() => { setError(""); setToolsOpen(true); }}><Ellipsis size={22}/></button>}
        </div>
      </header>
      {preview && <div className="security-strip demo-security" role="status">
        <ShieldCheck size={17} aria-hidden="true"/>
        <div><strong>演示模式已隔离</strong><span>这里的会话、文件和联系人都是本地样例，不会访问中继。</span></div>
        <button type="button" className="security-action" onClick={device}>查看设置</button>
      </div>}
      {active && !preview && <div className="security-strip" role="status">
        <ShieldCheck size={17} aria-hidden="true"/>
        <div><strong>端到端加密会话</strong><span>消息先在本机加密，当前联系人密钥已固定。</span></div>
        <button type="button" className="security-action" onClick={device}>设备安全</button>
      </div>}
      {active && remarkOpen && <ContactRemarkEditor key={"remark:" + peer} originalName={active.displayName} remark={activeRemark}
        onCancel={() => setRemarkOpen(false)}
        onSave={value => {
          if (!setRemark(peer, value)) return setNotice("无法保存备注，请检查本机存储空间");
          setRemarkOpen(false); setNotice("本机备注已保存");
        }}
        onClear={() => {
          if (!clearRemark(peer)) return setNotice("无法清除备注，请检查本机存储");
          setRemarkOpen(false); setNotice("本机备注已清除");
        }}/>}
      {active ? <Conversation key={peer} active={active} remark={activeRemark} revision={revision}
        localName={snapshot.displayName ?? "我"} avatar={appearance.value.avatar} foreground={foreground && !modal && !toolsOpen && !attachmentMode && !pluginEntry}
        jump={jumps[peer] ?? 0} demoMessages={demoMessages[peer] ?? []}
        textControls={{ menuRef, notice: setNotice, quote: m => {
          const excerpt = Array.from(m.body.replace(/\s+/g," ").trim()).slice(0,180).join("");
          // Quoted text is sent to the other device. Never include the private remark.
          setQuotes(q => ({ ...q, [peer]: (m.mine ? snapshot.displayName || "我" : active.displayName) + " · " + excerpt }));
          composerInput.current?.focus();
        }, changed: (seqs, recall) => {
          if (preview) setDemoMessages(old => ({ ...old, [peer]: (old[peer] ?? []).filter(m => recall || !seqs.includes(m.seq))
            .map(m => seqs.includes(m.seq) ? {...m, state:"recalled",body:"你撤回了一条消息"} : m) }));
          else void refresh().catch(failed);
        } }}
        working={working} sending={sending} act={act} retry={retry}
        refreshUnread={refreshUnread} failed={failed}/> :
        <section className="conversation-body" aria-label="聊天内容">
          <div className="welcome-state">
            <div className="welcome-art" aria-hidden="true"><MessageSquareMore size={40}/><span><LockKeyhole size={18}/></span></div>
            <h2>{configured ? "开始和朋友聊天" : "连接你的私密聊天空间"}</h2>
            <p>{configured ? "从左侧打开一个会话，或交换地址卡添加联系人。" : "连接自己的中继，和朋友交换设备地址卡。聊天记录只保存在本机。"}</p>
            <button className="primary-button" onClick={add}>
              {configured ? <UserPlus size={17} aria-hidden="true"/> : <Server size={17} aria-hidden="true"/>}
              {configured ? "添加联系人" : "前往设置连接服务器"}
            </button>
            <small>测试版尚未经过独立安全审计，请勿传输高敏感资料。</small>
          </div>
        </section>}
      {active && quote && <div className="quote-draft"><span>{quote}</span>
        <button className="icon-button" aria-label="取消引用" onClick={() => setQuotes(q => ({...q,[peer]:""}))}><X size={17}/></button></div>}
      {active && <MessageComposer ref={composerInput} draft={draft} key={`composer-${peer}`} onTools={() => setPluginEntry("tools")}
        onChange={value => setDrafts(current => ({ ...current, [peer]: value }))}
        onSend={() => void send()} onAttach={image => setAttachmentMode(image ? "image" : "file")}/>}
    </main>
    {pluginEntry && <PluginCenter ref={pluginCenter} entry={pluginEntry}
      onAction={applyPluginAction} onClose={() => setPluginEntry(null)}/>}
    {attachmentMode && <AttachmentDialog ref={attachmentDialog} room={active?.members?.length ? active : undefined} mode={attachmentMode} peer={peer} contacts={snapshot.contacts.filter(c => !c.members?.length)} remarks={remarks}
      onClose={() => setAttachmentMode(null)} onEnqueued={queueAttachment}/>}
    {toolsOpen && active && <div className="modal-backdrop" style={modal ? { display: "none" } : undefined}
      onMouseDown={e => { if (e.target === e.currentTarget) dismissModal(); }}>
      <section ref={toolsRef} className="dialog tools-dialog" role="dialog" aria-modal="true" aria-labelledby="history-title">
        <div className="dialog-head">
          <div className="dialog-icon"><Search size={19}/></div>
          <div><h2 id="history-title">{activeName}</h2><p>当前会话 · 本机记录</p></div>
          <button className="icon-button dialog-close" aria-label="关闭" onClick={dismissModal}><X size={18}/></button>
        </div>
        {!!active.members?.length && <details className="group-list"><summary>群名单 · {active.members.length} 人</summary>
          {active.members.map((n,i) => <div key={n}>{n}{i===0 && " · 发起人"}</div>)}
          <button className="text-button" onClick={()=>{setToolsOpen(false);open("manageGroup");}}>邀请与管理群成员</button></details>}
        <ChatTools key={peer} contact={active} remark={activeRemark} history={historyExport} demo={demoMessages[peer] ?? noMessages} revision={revision} working={working} act={act}/>
        <button type="button" className="remove-contact" disabled={busy || historyExport.running}
          onClick={() => open("removeContact")}><Trash2 size={16}/>{active.members?.length ? "停止接收此群消息" : "删除联系人"}</button>
      </section>
    </div>}
    <section hidden={modal !== "ai"} ref={modal === "ai" ? dialogRef : undefined} className={modal==="ai" ? "settings-page" : undefined} role={modal==="ai" ? "dialog" : undefined} aria-modal="true" aria-labelledby={modal==="ai" ? "dialog-title" : undefined}>
      <AssistantWindow visible={modal==="ai"} back={dismissModal} enabled={setAIEnabled}/>
    </section>
    {modal === "admin" && snapshot.mailboxId && <section ref={dialogRef} className="settings-page" role="dialog" aria-modal="true" aria-labelledby="dialog-title">
      <ServerAdmin relay={snapshot.relayUrl ?? ""} self={snapshot.mailboxId} back={dismissModal} changed={directory.retry}/>
    </section>}
    {modal === "device" && <section ref={dialogRef} className="settings-page" role="dialog" aria-modal="true" aria-labelledby="dialog-title">
      <Settings admin={() => open("admin")} ai={() => open("ai")} aiEnabled={aiEnabled} snapshot={snapshot} remarks={remarks} avatar={appearance.value.avatar} history={historyExport} back={dismissModal}
        offline={offline} refresh={() => void refreshInbox()} refreshing={refreshing} edit={() => open("profile")}
        customize={part => {setAppearancePart(part);open("appearance");}} plugins={() => setPluginEntry("manage")} connect={() => open("connect")}/>
    </section>}
    {modal && modal !== "admin" && modal !== "ai" && modal !== "device" && <div className="modal-backdrop" role="presentation" onMouseDown={e => {if(e.target===e.currentTarget)dismissModal()}}>
      <section key={modal} ref={dialogRef} className={modal === "appearance" ? "dialog appearance-dialog" : modal === "image" ? "dialog picture-dialog" : "dialog"} role="dialog" aria-modal="true" aria-labelledby="dialog-title">
        <div className="dialog-head">
          <div className="dialog-icon">
            {modal === "manageGroup" ? <UsersRound size={19}/> : modal === "removeContact" ? <Trash2 size={19}/> : modal === "profile" ? <UserRound size={19}/> : modal === "appearance" ? <Palette size={19}/> : modal === "connect" ? <Server size={19}/> : <KeyRound size={19}/>}
          </div>
          <div>
            <h2 id="dialog-title">{modal === "removeContact" && active?.members?.length ? "停止接收群消息" : titles[modal]}</h2>
            <p>{modal === "manageGroup" ? activeName : modal === "removeContact" ? "仅在本机生效" : modal === "profile" ? "修改本机昵称和头像" : modal === "appearance" ? "预览后保存，外观包可单独分享" :
              modal === "connect" ? "创建仅属于此设备的独立身份" :
              modal === "contact" ? "与对方交换设备地址卡" :
              "数据只在本机和你指定的设备间传递"}</p>
          </div>
          <button className="icon-button dialog-close" aria-label="关闭" onClick={dismissModal}><X size={18}/></button>
        </div>
        {modal === "manageGroup" && active?.memberIds?.length && <GroupManager key={peer} group={active} self={snapshot.mailboxId}
          directory={directory} changed={refresh} close={dismissModal}/>}
        {modal === "group" && <GroupForm directory={directory} self={snapshot.mailboxId} busy={busy} error={error} create={createGroup} close={dismissModal}/>}
        {modal === "profile" && <Profile name={snapshot.displayName ?? ""} avatar={appearance.value.avatar} save={saveProfile} close={dismissModal}/>}
        {modal === "appearance" && <AppearancePanel initialPart={appearancePart} contacts={snapshot.contacts.filter(c => !c.members?.length)} onSent={id=>void transfer(id)} name={snapshot.displayName ?? "设"} preferences={appearance} onClose={dismissModal}/>}
        {(modal === "connect" || modal === "contact") && <form className="dialog-form" onSubmit={submit} key={modal}>
          {modal === "connect" ? <>
            <label>中继 HTTPS 地址<input name="relayUrl" type="url" required placeholder="请输入完整的 HTTPS 地址" autoComplete="off" autoCapitalize="none" spellCheck={false}/></label>
            <label>此设备昵称<input name="displayName" required maxLength={48} placeholder="例如：小林的手机"/></label>
            <p className="field-help">默认无需接入密钥。昵称、设备地址和在线状态将显示给同一服务器的成员。每台设备独立注册。</p>
            <details className="enrollment-options">
              <summary>旧版或限制注册的服务器</summary>
              <label>接入密钥（可选）<input name="enrollmentToken" type="password" autoComplete="off" placeholder="仅在管理员开启限制时填写"/></label>
            </details>
          </> : <>
            <label>对方分享的 PC2 地址卡<textarea name="invite" required rows={4} placeholder="PC2-…" autoCapitalize="none"/></label><label>本机备注（可选）<input name="nickname" maxLength={48} placeholder="例如：小林的手机"/></label><div className="inline-caution"><ShieldAlert size={15}/>仅添加来自可信来源的地址卡。对方接受申请后再发送消息。</div>
          </>}
          {error && <p className="form-error" role="alert">{error}</p>}<div className="dialog-actions">{modal === "contact" && <button type="button" className="secondary-button" onClick={async () => {try {setInvite(await call("make_invite"));} catch(e) {failed(e)}}}><Clipboard size={15}/>生成我的地址卡</button>}<button className="primary-button" disabled={busy}>{busy ? "处理中…" : modal === "connect" ? "连接并创建身份" : "添加本机联系人"}</button></div>
          {invite && <div className="generated-code"><span>仅包含公开设备身份，不含私钥或信箱令牌</span><code>{invite}</code><button type="button" className="secondary-button" onClick={() => void copy()}>复制地址卡</button></div>}
        </form>}
        {modal === "removeContact" && active && <form className="dialog-form" onSubmit={submit}>
          <p className="remove-name">确定删除「{activeName}」{activeRemark && `（原名：${active.displayName}）`}吗？</p>
          {active.members?.length ? <p className="field-help">本机将停止接收并隐藏此群。其他设备的投递名单不会改变。</p> : <p className="field-help">聊天记录和已接收的附件保留在本机。重新添加同一设备后可以查看记录。</p>}
          <div className="inline-caution"><ShieldAlert size={18}/><span>将清除备注和草稿，取消发给对方的待发消息和文件。对方设备上的内容不受影响。</span></div>
          {error && <p role="alert" className="form-error">{error}</p>}
          <div className="dialog-actions">
            <button type="button" className="secondary-button" disabled={busy} onClick={dismissModal}>取消</button>
            <button className="danger-button" disabled={busy}>{busy ? "正在删除…" : "确认删除"}</button>
          </div>
        </form>}
        {modal === "revoke" && removal && <form className="dialog-form" onSubmit={submit}><div className="inline-caution"><ShieldAlert size={18}/>撤销后，所有尚未完成的收件人都将无法再下载服务器上的密文。已经保存到收件人设备的副本无法远程删除。</div>{error && <p className="form-error">{error}</p>}<div className="dialog-actions"><button type="button" className="secondary-button" onClick={() => open(null)}>保留文件</button><button className="danger-button" disabled={busy}>{busy ? "撤销中…" : "立即撤销并删除中继副本"}</button></div></form>}
        {modal === "image" && picture && <PictureViewer gallery={picture}/>}
      </section>
    </div>}
    {error && (!modal || modal === "device") && <div className="error-toast" role="alert"><ShieldAlert size={17}/><span>{error}</span><button aria-label="关闭错误提示" onClick={() => setError("")}><X size={15}/></button></div>}
    {notice && <div className="toast" role="status"><Check size={15}/><span>{notice}</span></div>}
  </div>;
}
export default App;
