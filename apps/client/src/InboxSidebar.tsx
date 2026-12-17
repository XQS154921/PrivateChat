import { ContactRound, MessageSquareMore, Plus, Puzzle, Search, Server, Settings2, UserPlus, UsersRound, X } from "lucide-react";
import { Members, type ServerMember, type useMembers } from "./Members";
import { avatarTone, initial } from "./avatar";
import { clock, day, preview, type Snapshot } from "./api";

export type InboxView = "messages" | "contacts";

type Props = {
  directory: ReturnType<typeof useMembers>;
  busy: boolean;
  onAddMember: (member: ServerMember) => void;
  snapshot: Snapshot;
  peer: string;
  view: InboxView;
  query: string;
  offline: boolean;
  onSelectView: (view: InboxView) => void;
  onSearch: (value: string) => void;
  onOpenChat: (peer: string) => void;
  avatar: string;
  onDevice: () => void;
  onServer: () => void;
  onPlugins: () => void;
  onAdd: () => void;
  onRequest: (peer: string, accept: boolean) => void;
};

export function InboxSidebar({
  directory, busy, onAddMember, snapshot, peer, view, query, offline, onSelectView, onSearch, onOpenChat, avatar, onDevice, onServer, onPlugins, onAdd, onRequest,
}: Props) {
  const isContacts = view === "contacts";
  const title = isContacts ? "联系人" : "消息";
  const configured = !!snapshot.mailboxId;
  const deviceLabel = snapshot.displayName ?? "本机设备";
  const search = query.trim().toLocaleLowerCase();
  const contacts = snapshot.contacts
    .filter(contact => contact.displayName.toLocaleLowerCase().includes(search))
    .sort((a, b) => isContacts ? a.displayName.localeCompare(b.displayName, "zh-CN") : b.time - a.time);
  const relayStatus = preview ? "交互预览" : offline ? "中继离线" : configured ? "中继已配置" : "尚未连接中继";

  return <>
    <nav className="workspace-rail" aria-label="主导航">
      <div className="rail-brand" title="Private Chat"><MessageSquareMore size={24} aria-hidden="true"/></div>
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
      <header className="sidebar-header">
        <div className="sidebar-heading">
          <span className="wordmark">Private Chat</span>
          <h1>{title}</h1>
        </div>
        <button className="icon-button add-button" type="button" aria-label="添加联系人" title="添加联系人" onClick={onAdd}>
          <Plus size={22} aria-hidden="true"/>
        </button>
      </header>
      <div className="search-box">
        <Search size={17} aria-hidden="true"/>
        <input type="search" autoComplete="off" aria-label="搜索联系人" placeholder="搜索联系人"
          value={query} onChange={event => onSearch(event.target.value)}/>
        {query && <button type="button" className="icon-button search-clear" aria-label="清除搜索"
          onClick={() => onSearch("")}><X size={16} aria-hidden="true"/></button>}
      </div>
      <div className="contact-list">
        {snapshot.requests.length > 0 && <section className="friend-requests" aria-label="好友申请">
          <div className="friend-requests-title"><UserPlus size={16} aria-hidden="true"/><span>好友申请</span><b>{snapshot.requests.length}</b></div>
          {snapshot.requests.map(request => <div className="friend-request" key={request.mailboxId}>
            <div className="friend-request-name">
              <span className={`avatar ${avatarTone(request.mailboxId)}`} aria-hidden="true">{initial(request.displayName)}</span>
              <strong>{request.displayName}</strong>
            </div>
            <p>接受后请与对方核对安全码。</p>
            <div className="request-actions">
              <button className="request-accept" onClick={() => onRequest(request.mailboxId, true)}>接受并核验</button>
              <button className="request-reject" onClick={() => onRequest(request.mailboxId, false)}>忽略</button>
            </div>
          </div>)}
        </section>}
        {isContacts && configured && !preview && <Members directory={directory} snapshot={snapshot} query={search}
          onOpen={onOpenChat} onAdd={onAddMember} busy={busy}/>}
        {isContacts && configured && !preview && !!contacts.length && <h2 className="contact-group-title">我的联系人</h2>}
        {!contacts.length && !(isContacts && directory.members.length) && <div className="sidebar-empty">
          <span className="empty-orbit"><UsersRound size={22} aria-hidden="true"/></span>
          <strong>{search ? "没有匹配的联系人" : configured ? "还没有联系人" : "创建本机身份"}</strong>
          {!search && <button className="text-button" onClick={onAdd}>{configured ? "添加联系人" : "连接自建服务器"}</button>}
        </div>}
        {contacts.map(contact => {
          const selected = peer === contact.mailboxId;
          const time = contact.time > 0 && (day(contact.time) === "今天" ? clock(contact.time) : day(contact.time));
          return <button type="button" className={`contact-item${selected ? " active" : ""}`}
            aria-current={selected ? "true" : undefined} key={contact.mailboxId} onClick={() => onOpenChat(contact.mailboxId)}>
            <span className={`avatar ${avatarTone(contact.mailboxId)}`} aria-hidden="true">{initial(contact.displayName)}</span>
            <span className="contact-lines">
              <strong>{contact.displayName}</strong>
              <span>{isContacts ? (contact.verified ? "已核验设备" : "待核验设备") : contact.last || "暂无消息"}</span>
            </span>
            <span className="contact-meta">
              {!isContacts && time && <span className="contact-time">{time}</span>}
              {!!contact.unread && <span className="unread" aria-label={`${contact.unread} 条未读消息`}>{contact.unread > 99 ? "99+" : contact.unread}</span>}
            </span>
          </button>;
        })}
      </div>
      <button className="relay-footer" type="button" onClick={onServer} aria-label="服务器设置"
        title={snapshot.relayUrl ?? "服务器设置"}>
        <span className="relay-icon"><Server size={17} aria-hidden="true"/></span>
        <span className="relay-label"><strong>{relayStatus}</strong>
          {snapshot.pending > 0 && <span>{snapshot.pending} 条密文等待核验</span>}
        </span>
        <span className={`relay-dot${configured && !offline ? " ready" : offline ? " offline" : ""}`} aria-hidden="true"/>
      </button>
    </aside>
  </>;
}
