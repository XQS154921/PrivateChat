import { ChevronDown, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { call, friendly, preview, type Snapshot } from "./api";
import { avatarTone, initial } from "./avatar";
import { remarkFor, type ContactRemarks } from "./contactRemarks";

export type ServerMember = { mailboxId: string; displayName: string; online: boolean; invite: string };

export function useMembers(visible: boolean, list: boolean, displayName: string | null) {
  const [members, setMembers] = useState<ServerMember[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [refresh, setRefresh] = useState(0);
  useEffect(() => {
    if (!visible || preview) return;
    let active = true;
    let timer: number;
    async function sync() {
      if (list) setLoading(true);
      try {
        const result = await call<ServerMember[]>("sync_members", { list });
        if (active && list) {
          setMembers(result);
          setError("");
        }
      } catch (e) {
        if (active && list) setError(friendly(e));
      } finally {
        if (active) {
          setLoading(false);
          timer = window.setTimeout(sync, 30000);
        }
      }
    }
    void sync();
    return () => { active = false; window.clearTimeout(timer); };
  }, [visible, list, refresh, displayName]);
  return { members, loading, error, retry: () => setRefresh(n => n + 1) };
}

export function Members({ directory, snapshot, query, onOpen, onAdd, busy, remarks }: {
  directory: ReturnType<typeof useMembers>;
  snapshot: Snapshot;
  query: string;
  onOpen: (id: string) => void;
  onAdd: (member: ServerMember) => void;
  busy: boolean;
  remarks: ContactRemarks;
}) {
  const { members, loading, error, retry } = directory;
  const [expanded, setExpanded] = useState(true);
  const contacts = new Set(snapshot.contacts.map(c => c.mailboxId));
  const requests = new Set(snapshot.requests.map(c => c.mailboxId));
  const nameOf = (member: ServerMember) => member.mailboxId === snapshot.mailboxId ? member.displayName : (remarkFor(remarks, member.mailboxId) || member.displayName);
  const rows = members.filter(m => nameOf(m).toLocaleLowerCase().includes(query) || m.displayName.toLocaleLowerCase().includes(query) || m.mailboxId.includes(query))
    .sort((a, b) => Number(b.online) - Number(a.online) || nameOf(a).localeCompare(nameOf(b), "zh-CN"));
  return <section className="members" aria-label="服务器成员">
    <header>
      <button className="members-toggle" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
        <ChevronDown className="members-chevron" size={16}/><strong>服务器成员</strong>
        {!error && <small>{members.filter(m => m.online).length} 在线 / {members.length} 人</small>}
      </button>
      <button className="icon-button" aria-label="刷新服务器成员" disabled={loading} onClick={retry}><RefreshCw size={15}/></button>
    </header>
    {expanded && (error ? <p role="status">{error}</p> : !rows.length && <p>{loading ? "正在获取成员…" : "暂无匹配成员"}</p>)}
    {expanded && rows.map(member => {
      const id = member.mailboxId;
      const self = id === snapshot.mailboxId;
      const name = nameOf(member);
      const alias = !self && name !== member.displayName;
      return <div className="member" key={id}>
        <span className={`avatar ${avatarTone(id)}`}>{initial(name)}</span>
        <div><strong>{name}{self && "（我）"}</strong>
          <small>{alias && `原名：${member.displayName} · `}<span className={member.online && !error ? "online" : ""}>{error ? "状态未知" : member.online ? "在线" : "离线"}</span> · {id.slice(0, 8)}</small>
        </div>
        {!self && (requests.has(id) ? <small>待处理</small> : contacts.has(id) ?
          <button className="text-button" onClick={() => onOpen(id)}>聊天</button> :
          <button className="text-button" disabled={busy} aria-label={`添加 ${name}`} onClick={() => onAdd(member)}>添加</button>)}
      </div>;
    })}
  </section>;
}
