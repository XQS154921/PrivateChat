import { useEffect, useState } from "react";
import { Archive, Files, Search } from "lucide-react";
import { AttachmentCard, type Action } from "./AttachmentCard";
import { call, friendly, preview, type Contact, type FileView, type Message } from "./api";

type Summary = { messages: number; files: number; skipped: number };
type Page = { messages: Message[]; hasOlder: boolean };

export function useChatExport() {
  const [includeFiles, setFiles] = useState(true);
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState({ id: "", text: "", error: false });
  async function save(peer: string) {
    if (running || !peer) return;
    setRunning(true);
    setReport({ id: peer, text: "", error: false });
    try {
      const result = await call<Summary | null>("export_chat", { peer, includeFiles });
      if (result) setReport({ id: peer, error: false, text:
        `已导出 ${result.messages} 条消息和 ${result.files} 个附件。` +
        (result.skipped ? `另有 ${result.skipped} 条附件消息仅保留文件名。` : "") + "解压后打开 index.html 阅读。" });
    } catch (e) { setReport({ id: peer, error: true, text: friendly(e) }); }
    finally { setRunning(false); }
  }
  return { includeFiles, setFiles, save, running, report };
}

export function ExportChat({ contact, history, remark = "" }: { contact: Contact; history: ReturnType<typeof useChatExport>; remark?: string }) {
  const name = remark || contact.displayName;
  return <div className="settings-export">
    <label><input type="checkbox" checked={history.includeFiles} disabled={history.running}
      onChange={e => history.setFiles(e.target.checked)}/>包含本机已完整接收的附件</label>
    <p>仅导出与「{name}」的聊天记录。ZIP 文件未加密，未接收或已清理的附件仅保留文件名。</p>
    <button className="primary-button" disabled={history.running} onClick={() => history.save(contact.mailboxId)}>
      <Archive size={17}/>{history.running ? "正在导出…" : "导出当前会话"}
    </button>
    {history.report.id === contact.mailboxId && history.report.text &&
      <p role={history.report.error ? "alert" : "status"}>{history.report.text}</p>}
  </div>;
}

export function ChatTools({ contact, remark, history, demo, working, act, revision }: {
  contact: Contact;
  remark: string;
  history: ReturnType<typeof useChatExport>;
  demo: Message[];
  working: string[];
  act: (action: Action, file: FileView, gallery?: Message[]) => Promise<void>;
  revision: number;
}) {
  const [tab, setTab] = useState<"search" | "files" | "export">("search");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<Message[]>([]);
  const [older, setOlder] = useState(false);
  const [before, setBefore] = useState<number>();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const peer = contact.mailboxId;
  const displayName = remark || contact.displayName;
  const filesOnly = tab === "files";
  function reset() {
    setQuery("");
    setBefore(undefined);
    setItems([]);
    setOlder(false);
    setLoading(true);
    setError("");
  }
  useEffect(() => {
    if (tab === "export") return;
    let live = true;
    const timer = setTimeout(async () => {
      try {
        const matches = preview ? demo.filter(m => (!before || m.seq < before) && (!filesOnly || m.file) &&
          m.body.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())).slice().reverse() : [];
        const page: Page = preview ? { messages: matches.slice(0,60).reverse(), hasOlder: matches.length > 60 }
          : await call("search_history", { peer, before: before ?? null, query, filesOnly });
        if (live) {
          const results = page.messages.slice().reverse();
          setItems(old => before ? [...old.filter(m => m.seq >= before), ...results] : results);
          setOlder(page.hasOlder);
          setError("");
        }
      } catch (e) { if (live) setError(friendly(e)); }
      finally { if (live) setLoading(false); }
    }, query ? 240 : 0);
    return () => { live = false; clearTimeout(timer); };
  }, [tab, peer, before, query, filesOnly, demo, revision]);
  return <div className="chat-tools">
    <div className="chat-tabs">
      <button aria-pressed={tab === "search"} onClick={() => { if (tab !== "search") { reset(); setTab("search"); } }}><Search size={15}/>查找聊天记录</button>
      <button aria-pressed={filesOnly} onClick={() => { if (!filesOnly) { reset(); setTab("files"); } }}><Files size={15}/>聊天文件</button>
      <button aria-pressed={tab === "export"} onClick={() => setTab("export")}><Archive size={15}/>导出</button>
    </div>
    {tab === "export" ? <ExportChat history={history} contact={contact} remark={remark}/> : <>
      <input className="history-search" type="search" aria-label={filesOnly ? "搜索文件名" : "搜索聊天记录"}
        placeholder={filesOnly ? "搜索文件名或图片名" : "输入关键词查找历史消息"} maxLength={240}
        value={query} onChange={e => { reset(); setQuery(e.target.value); }}/>
      <div className="history-results" key={tab + query}>
        {error && <p role="alert">{error}</p>}
        {!loading && !error && !items.length && <p>{query ? "没有匹配结果" : filesOnly ? "这个会话还没有文件" : "暂无聊天记录"}</p>}
        {items.map(m => <article key={m.seq}>
          <small>{m.mine ? "我" : displayName} · {new Date(m.at * 1000).toLocaleString("zh-CN")}</small>
          {m.file ? <AttachmentCard gallery={items} message={m} working={working.includes(m.file.id)} act={act}/> : <p>{m.body}</p>}
        </article>)}
        {loading && <p role="status">正在查找…</p>}
        {older && !loading && items.length > 0 && <button className="text-button" onClick={() => {
          setLoading(true); setBefore(items[items.length-1].seq);
        }}>加载更早的记录</button>}
      </div>
    </>}
  </div>;
}
