import { useState } from "react";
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
    <p className="field-help">至少选 2 人，无需互加好友。请使用支持群聊的版本。名单创建后固定，群消息将发给全部受邀设备，包括尚未接受邀请的设备。</p>
    {error && <p className="form-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="secondary-button" onClick={close} disabled={busy}>取消</button>
      <button className="primary-button" disabled={!ready}>{busy ? "正在创建…" : "创建并邀请"}</button>
    </div>
  </form>;
}
