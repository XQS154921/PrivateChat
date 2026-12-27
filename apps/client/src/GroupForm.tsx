import { useState } from "react";
import { call, friendly, type Contact } from "./api";
import { Check, UsersRound } from "lucide-react";
import type { useMembers } from "./Members";
import { avatarTone, initial } from "./avatar";
import "./groups.css";

type Props = {
  directory: ReturnType<typeof useMembers>;
  self: string | null;
  busy: boolean;
  error: string;
  create: (title: string, ids: string[]) => void;
  close: () => void;
};

export function GroupForm({directory, self, busy, error, create, close}: Props) {
  const [title, setTitle] = useState("");
  const [query, setQuery] = useState("");
  const [ids, setIds] = useState<string[]>([]);
  const members = directory.members.filter(m => m.mailboxId !== self);
  const visible = members.filter(m => (m.displayName + " " + m.mailboxId).toLowerCase().includes(query.trim().toLowerCase()));
  const ready = !busy && title.trim() && ids.length >= 2 && ids.every(id => members.some(m => m.mailboxId === id));
  function toggle(id: string) {
    setIds(prev => prev.includes(id) ? prev.filter(item => item !== id) : [...prev, id]);
  }
  return <form className="dialog-form group-form" onSubmit={e => {
    e.preventDefault();
    if (ready) create(title.trim(), ids);
  }}>
    <label>群名称<input autoFocus maxLength={48} value={title} onChange={e => setTitle(e.target.value)} placeholder="给群聊起个名字"/></label>
    <div className="group-count"><UsersRound size={17}/>服务器成员 <span>已选 {ids.length} / 15</span></div>
    <input aria-label="搜索服务器成员" value={query} onChange={e => setQuery(e.target.value)} placeholder="搜索昵称或设备 ID"/>
    <div className="group-picker">
      {visible.map(m => {
        const chosen = ids.includes(m.mailboxId);
        return <button key={m.mailboxId} type="button" aria-pressed={chosen}
          disabled={busy || (!chosen && ids.length >= 15)} onClick={() => toggle(m.mailboxId)}>
          <span className={"avatar " + avatarTone(m.mailboxId)}>{initial(m.displayName)}</span>
          <span>{m.displayName}<small>{m.online ? "在线" : "离线"} · {m.mailboxId.slice(0,8)}</small></span>
          {chosen && <Check size={18}/>}
        </button>;
      })}
      {!visible.length && <p className="field-help">{directory.loading ? "正在获取成员…" : query ? "没有匹配的成员" : "还没有其他设备，请让对方连接同一服务器。"}</p>}
    </div>
    {directory.error && <button className="text-button" type="button" onClick={directory.retry}>{directory.error} · 重试</button>}
    <p className="field-help">至少选 2 人，无需互加好友。请使用支持群聊的版本。群主可随时调整名单。群消息及附件发给所有受邀设备，包括尚未接受邀请的设备。</p>
    {error && <p className="form-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="secondary-button" onClick={close} disabled={busy}>取消</button>
      <button className="primary-button" disabled={!ready}>{busy ? "正在创建…" : "创建并邀请"}</button>
    </div>
  </form>;
}

type ManagerProps = Pick<Props,"directory"|"self"|"close"> & {group:Contact;changed:()=>Promise<void>};

export function GroupManager({group,directory,self,changed,close}:ManagerProps) {
  const ids=group.memberIds ?? [];
  const owner=ids[0]===self;
  const [adding,setAdding]=useState(false);
  const [query,setQuery]=useState("");
  const [selected,setSelected]=useState<string[]>([]);
  const [removing,setRemoving]=useState("");
  const [busy,setBusy]=useState(false);
  const [status,setStatus]=useState("");
  const candidates=directory.members.filter(m=>!ids.includes(m.mailboxId) && m.mailboxId!==self);
  const available=16-ids.length;
  const chosen=selected.filter(id=>candidates.some(m=>m.mailboxId===id));
  const matches=(s:string)=>s.toLowerCase().includes(query.trim().toLowerCase());

  async function act(action:"invite"|"remove"|"dismiss", targets:string[]) {
    if (busy) return;
    setBusy(true); setStatus("");
    try {
      const message=await call<string>("change_group",{id:group.mailboxId,action,ids:targets});
      await changed();
      setAdding(false); setSelected([]); setQuery(""); setRemoving(""); setStatus(message);
    } catch (e) { setStatus(friendly(e)); } finally { setBusy(false); }
  }
  return <div className="dialog-form room-manager">
    <div className="room-tabs">
      <button disabled={busy} aria-pressed={!adding} onClick={()=>{setAdding(false);setQuery("");}}>群成员 · {ids.length}</button>
      <button disabled={busy || available<=0} aria-pressed={adding} onClick={()=>{setAdding(true);setQuery("");setRemoving("");setStatus("");}}>{available>0?"邀请成员":"人数已满"}</button>
    </div>
    {!adding && owner && !!group.pendingMembers?.length && <section className="room-requests">
      <strong>邀请申请</strong>
      {group.pendingMembers.map(([id,from])=>{
        const candidate=candidates.find(m=>m.mailboxId===id);
        return <div className="room-person" key={id}>
          <span>{candidate?.displayName || "正在核对成员"}<small>{from} 邀请 · {id.slice(0,8)}</small></span>
          <button disabled={!candidate || busy || available<=0} onClick={()=>void act("invite",[id])}>同意</button>
          <button disabled={busy} onClick={()=>void act("dismiss",[id])}>忽略</button>
        </div>;
      })}
    </section>}
    <input type="search" aria-label="搜索成员" placeholder="搜索昵称或设备 ID" value={query} onChange={e=>setQuery(e.target.value)}/>
    <div className="group-picker">
      {adding ? candidates.filter(m=>matches(m.displayName+" "+m.mailboxId)).map(m=>{
        const picked=chosen.includes(m.mailboxId);
        return <button key={m.mailboxId} aria-pressed={picked} disabled={busy || (!picked && chosen.length>=available)}
          onClick={()=>setSelected(picked?chosen.filter(id=>id!==m.mailboxId):[...chosen,m.mailboxId])}>
          <span className={"avatar "+avatarTone(m.mailboxId)}>{initial(m.displayName)}</span>
          <span>{m.displayName}<small>{m.online?"在线":"离线"} · {m.mailboxId.slice(0,8)}</small></span>
          {picked && <Check size={18}/>}
        </button>;
      }) : ids.map((id,index)=>{
        const label=group.members?.[index] ?? id;
        if (!matches(label+" "+id)) return null;
        const name=label.replace(/ · [a-f0-9]{8}$/i,"");
        return <div className="room-person" key={id}>
          <span className={"avatar "+avatarTone(id)}>{initial(name)}</span>
          <span>{name}{id===self && "（我）"}<small>{index===0?"群主":"成员"} · {id.slice(0,8)}</small></span>
          {owner && index>0 && <button className="remove-person" disabled={busy} onClick={()=>setRemoving(id)}>移除</button>}
        </div>;
      })}
      {adding && !candidates.some(m=>matches(m.displayName+" "+m.mailboxId)) && <p className="field-help">{directory.loading?"正在加载…":"没有可邀请的成员"}</p>}
    </div>
    {directory.error && <button className="text-button" onClick={directory.retry}>成员目录加载失败，点击重试</button>}
    {removing && ids.includes(removing) && <div className="room-confirm">
      <strong>移除 {group.members?.[ids.indexOf(removing)]}？</strong>
      <p>已投递的消息和文件无法收回。其他设备同步后停止向该成员发送。</p>
      <div className="dialog-actions"><button className="secondary-button" disabled={busy} onClick={()=>setRemoving("")}>取消</button>
        <button className="danger-button" disabled={busy} onClick={()=>void act("remove",[removing])}>确认移除</button></div>
    </div>}
    {!!group.pendingChanges && <p role="status">正在同步名单，还有 {group.pendingChanges} 台设备待投递。</p>}
    <p className="field-help">{owner ? "群主可直接邀请或移除成员。" : "邀请申请由群主确认。"}名单包含受邀设备。请所有成员更新客户端，旧版不会同步变更。变更时未发出的消息和附件需重新发送。</p>
    {status && <p role="status">{status}</p>}
    <div className="dialog-actions">
      <button className="secondary-button" disabled={busy} onClick={close}>关闭</button>
      {adding && <button className="primary-button" disabled={!chosen.length || chosen.length>available || busy} onClick={()=>void act("invite",chosen)}>
        {busy?"处理中…":owner?"发送邀请":"申请邀请"} · {chosen.length}/{available}</button>}
    </div>
  </div>;
}
