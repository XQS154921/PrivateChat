import { HomeScene } from "./appearance/HomeScene";
import { useEffect, useRef, useState } from "react";
import { Pin, Send, ContactRound, MessageSquareMore, Plus, Puzzle, Search, Settings2, ShieldCheck, UserPlus, UsersRound, X } from "lucide-react";
import { Members, type ServerMember, type useMembers } from "./Members";
import { avatarTone, initial } from "./avatar";
import { clock, day, preview, type Snapshot } from "./api";
import { remarkFor, type ContactRemarks } from "./contactRemarks";

export type InboxView = "messages" | "contacts";

type Props = {
  pins: string[];
  drafts: Record<string,string>;
  directory: ReturnType<typeof useMembers>;
  busy: boolean;
  onAddMember: (member: ServerMember) => void;
  snapshot: Snapshot;
  peer: string;
  view: InboxView;
  query: string;
  onSelectView: (view: InboxView) => void;
  onSearch: (value: string) => void;
  onContactTools: (peer: string) => void;
  onOpenChat: (peer: string) => void;
  avatar: string;
  onDevice: () => void;
  onPlugins: () => void;
  onAdd: () => void;
  onGroup: () => void;
  onRequest: (peer: string, accept: boolean) => void;
  remarks: ContactRemarks;
};

export function InboxSidebar({
  pins, drafts, directory, busy, onAddMember, snapshot, peer, view, query, onSelectView, onSearch, onOpenChat, onContactTools, avatar, onDevice, onPlugins, onGroup, onAdd, onRequest, remarks,
}: Props) {
  const searchInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      const input = searchInput.current;
      if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "k" ||
          !input?.getClientRects().length || document.querySelector(".modal-backdrop, .settings-page")) return;
      event.preventDefault();
      input.focus();
      input.select();
    }
    window.addEventListener("keydown", focusSearch);
    return () => window.removeEventListener("keydown", focusSearch);
  }, []);
  const isContacts = view === "contacts";
  const title = isContacts ? "联系人" : "消息";
  const configured = !!snapshot.mailboxId;
  const deviceLabel = snapshot.displayName ?? "本机设备";
  const search = query.trim().toLocaleLowerCase();
  const [filter, setFilter] = useState("全部");
  const unread = snapshot.contacts.filter(c => c.unread).length;
  const contacts = snapshot.contacts
    .filter(c => isContacts || filter === "全部" || (filter === "置顶" ? pins.includes(c.mailboxId) : filter === "群聊" ? c.members?.length : filter === "未读" ? c.unread : drafts[c.mailboxId]?.trim()))
    .map(contact => {
      const alias = remarkFor(remarks, contact.mailboxId);
      return { contact, alias, name: alias || contact.displayName };
    })
    .filter(({ contact, name }) => name.toLocaleLowerCase().includes(search) || (!isContacts && contact.last.toLocaleLowerCase().includes(search)) || contact.displayName.toLocaleLowerCase().includes(search))
    .sort((a, b) => isContacts ? a.name.localeCompare(b.name, "zh-CN") : Number(pins.includes(b.contact.mailboxId)) - Number(pins.includes(a.contact.mailboxId)) || b.contact.time - a.contact.time);
  return <>
    <nav className="workspace-rail" aria-label="主导航">
      <div className="rail-brand" title="Private Chat"><Send size={23} aria-hidden="true"/></div>
      <button type="button" className="rail-button" aria-label="消息" aria-pressed={!isContacts}
        title="消息" onClick={() => onSelectView("messages")}>
        <MessageSquareMore size={22} aria-hidden="true"/><span>消息</span>
      </button>
      <button type="button" className="rail-button" aria-label="联系人" aria-pressed={isContacts}
        title="联系人" onClick={() => onSelectView("contacts")}>
        <ContactRound size={22} aria-hidden="true"/><span>联系人</span>
      </button>
      <button type="button" className="rail-button" aria-label="插件管理" title="插件管理" onClick={onPlugins}>
        <Puzzle size={22} aria-hidden="true"/><span>插件</span>
      </button>
      <button type="button" className="rail-button rail-device" aria-label="设备设置"
        title="设置" onClick={onDevice}>
        {avatar || snapshot.displayName ? <span className="rail-initial" aria-hidden="true">{avatar ? <img src={avatar} alt=""/> : initial(deviceLabel)}</span> :
          <Settings2 size={22} aria-hidden="true"/>}
        <span>设置</span>
      </button>
    </nav>

    <aside className="sidebar" aria-label={isContacts ? "联系人列表" : "消息列表"}>
      <HomeScene/>
      <header className="sidebar-header">
        <div className="sidebar-heading">

          <h1>{title}</h1>
        </div>
        {configured && !preview && <button type="button" className="start-group" onClick={onGroup}><UsersRound size={17}/>建群</button>}
        <button className="icon-button add-button" type="button" aria-label="添加联系人" title="添加联系人" onClick={onAdd}>
          <Plus size={22} aria-hidden="true"/>
        </button>
      </header>
      <div className="search-box">
        <Search size={17} aria-hidden="true"/>
        <input ref={searchInput} type="search" title="搜索 (Ctrl + K)" aria-keyshortcuts="Control+k Meta+k" autoComplete="off" aria-label="搜索联系人" placeholder={isContacts ? "搜索联系人" : "搜索联系人或最近消息"}
          onKeyDown={event => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing && search && contacts.length) {
              onOpenChat(contacts[0].contact.mailboxId);
            }
          }}
          value={query} onChange={event => onSearch(event.target.value)}/>
        {query && <button type="button" className="icon-button search-clear" aria-label="清除搜索"
          onClick={() => onSearch("")}><X size={16} aria-hidden="true"/></button>}
      </div>
      {preview && <section className="demo-console" aria-label="本地演示控制台">
        <div className="demo-console-head">
          <span className="demo-console-mark"><ShieldCheck size={16} aria-hidden="true"/></span>
          <div>
            <strong>本地演示</strong>
            <span>不会连接中继，也不会发送消息</span>
          </div>
          <span className="demo-live-dot" aria-label="演示模式已启用"/>
        </div>
        <div className="demo-console-grid">
          <span><b>6</b> 个会话</span>
          <span><b>3</b> 个入口</span>
          <span><b>0</b> 次外发</span>
        </div>
        <div className="demo-console-actions">
          <button type="button" onClick={onPlugins}><Puzzle size={14} aria-hidden="true"/>看插件</button>
          <button type="button" onClick={onDevice}><Settings2 size={14} aria-hidden="true"/>看设置</button>
        </div>
      </section>}
      {!isContacts && <div className="inbox-tabs">
        {["全部","置顶","未读","群聊","草稿"].map(label => <button key={label} aria-pressed={filter === label}
          onClick={() => setFilter(label)}>{label}{label === "未读" && unread > 0 && " " + unread}</button>)}
      </div>}
      <div className="contact-list">
        {snapshot.requests.length > 0 && <section className="friend-requests" aria-label="申请与邀请">
          <div className="friend-requests-title"><UserPlus size={16} aria-hidden="true"/><span>申请与邀请</span><b>{snapshot.requests.length}</b></div>
          {snapshot.requests.map(request => <div className="friend-request" key={request.mailboxId}>
            <div className="friend-request-name">
              <span className={`avatar ${avatarTone(request.mailboxId)}`} aria-hidden="true">{initial(request.displayName)}</span>
              <strong>{request.displayName}</strong>
            </div>
            {request.members?.length ? <details className="group-list"><summary>{request.members[0]} 邀请你加入群聊 · 名单 {request.members.length} 人</summary>
              {request.members.map(n => <div key={n}>{n}</div>)}<p>确认名单后再加入。群消息将发给名单中的所有设备，含尚未接受邀请的设备。</p></details> : <p>请确认你认识对方。</p>}
            <div className="request-actions">
              <button className="request-accept" onClick={() => onRequest(request.mailboxId, true)}>{request.members?.length ? "加入群聊" : "接受申请"}</button>
              <button className="request-reject" onClick={() => onRequest(request.mailboxId, false)}>忽略</button>
            </div>
          </div>)}
        </section>}
        {isContacts && configured && !preview && <Members directory={directory} snapshot={snapshot} query={search} remarks={remarks}
          onOpen={onOpenChat} onAdd={onAddMember} busy={busy}/>}
        {isContacts && configured && !preview && !!contacts.length && <h2 className="contact-group-title">我的联系人</h2>}
        {!contacts.length && !(isContacts && directory.members.length) && <div className="sidebar-empty">
          <span className="empty-orbit"><UsersRound size={22} aria-hidden="true"/></span>
          <strong>{!isContacts && filter !== "全部" ? "没有匹配的会话" : search ? "没有匹配的联系人" : configured ? "还没有联系人" : "创建本机身份"}</strong>
          {!search && (isContacts || filter === "全部") && <button className="text-button" onClick={onAdd}>{configured ? "添加联系人" : "前往设置连接服务器"}</button>}
        </div>}
        {contacts.map(({ contact, alias, name }) => {
          const selected = peer === contact.mailboxId;
          const time = contact.time > 0 && (day(contact.time) === "今天" ? clock(contact.time) : day(contact.time));
          const draft = drafts[contact.mailboxId]?.trim();
          const detail = isContacts ? (contact.members?.length ? "群聊 · " + contact.members.length + " 人名单" : "加密聊天") : draft ? <><b className="draft-label">[草稿] </b>{draft}</> : contact.last || "暂无消息";
          return <button type="button" className={`contact-item${selected ? " active" : ""}`}
            aria-current={selected ? "true" : undefined} key={contact.mailboxId} onClick={() => onOpenChat(contact.mailboxId)}
            onContextMenu={e => { e.preventDefault(); onContactTools(contact.mailboxId); }}>
            <span className={`avatar ${avatarTone(contact.mailboxId)}`} aria-hidden="true">{contact.members?.length ? <UsersRound size={22}/> : initial(name)}</span>
            <span className="contact-lines">
              <strong>{!isContacts && pins.includes(contact.mailboxId) && <Pin size={13} aria-label="置顶"/>} {name}</strong>
              <span>{alias && `原名：${contact.displayName} · `}{detail}</span>
            </span>
            <span className="contact-meta">
              {!isContacts && time && <span className="contact-time">{time}</span>}
              {!!contact.unread && <span className="unread" aria-label={`${contact.unread} 条未读消息`}>{contact.unread > 99 ? "99+" : contact.unread}</span>}
            </span>
          </button>;
        })}
      </div>
    </aside>
  </>;
}
