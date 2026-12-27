import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { AttachmentCard, type Action } from "./AttachmentCard";
import { avatarTone, initial } from "./avatar";
import { call, clock, day, preview, type Contact, type FileView, type Message } from "./api";

import { useTextActions, type TextControls } from "./TextActions";

type HistoryPage = { messages: Message[]; hasOlder: boolean };

type Props = {
  textControls: TextControls;
  active: Contact;
  remark: string;
  localName: string;
  avatar: string;
  revision: number;
  foreground: boolean;
  jump: number;
  demoMessages: Message[];
  working: string[];
  sending: number[];
  act: (action: Action, file: FileView, gallery?: Message[]) => Promise<void>;
  retry: (seq: number) => Promise<void>;
  refreshUnread: () => Promise<void>;
  failed: (error: unknown) => void;
};

const emptyHistory: HistoryPage = { messages: [], hasOlder: false };
const atBottom = (node: HTMLElement) =>
  node.clientHeight > 0 && node.scrollHeight - node.scrollTop - node.clientHeight <= 2;

export function Conversation({
  active, remark, localName, avatar, revision, foreground, jump, demoMessages, working, sending, act, retry,
  textControls, refreshUnread, failed,
}: Props) {
  const peer = active.mailboxId;
  const peerName = remark || active.displayName;
  const [history, setHistory] = useState(emptyHistory);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [atLatest, setAtLatest] = useState(false);
  const scroll = useRef<HTMLElement>(null);
  const stack = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const previousJump = useRef(jump);
  const anchor = useRef<{ seq: number; top: number } | null>(null);
  const readThrough = useRef(0);
  const messages = preview ? demoMessages : history.messages;
  const actions = useTextActions(messages, peer, textControls, failed);
  const latest = messages.at(-1)?.seq;
  const hasMessages = messages.length > 0;
  const loadedFrom = useEffectEvent(() => history.messages[0]?.seq ?? null);

  useEffect(() => {
    if (preview) return;
    let cancelled = false;
    const from = loadedFrom();
    call<HistoryPage>("history", { peer, from }).then(page => {
      if (cancelled) return;
      setHistory(current => {
        // An older page can finish while this refresh is in flight.
        const prefix = from === null ? [] : current.messages.filter(message => message.seq < from);
        return prefix.length ? { ...current, messages: [...prefix, ...page.messages] } : page;
      });
    }).catch(error => { if (!cancelled) failed(error); });
    return () => { cancelled = true; };
  }, [peer, revision, failed]);

  async function older() {
    const before = messages[0]?.seq;
    if (before === undefined || loadingOlder) return;
    setLoadingOlder(true);
    try {
      const page = await call<HistoryPage>("history", { peer, before });
      const node = scroll.current?.querySelector<HTMLElement>(`[data-seq="${before}"]`);
      if (!scroll.current) return;
      if (node) anchor.current = { seq: before, top: node.getBoundingClientRect().top };
      follow.current = false;
      setHistory(current => ({ messages: [...page.messages, ...current.messages], hasOlder: page.hasOlder }));
    } catch (error) {
      if (scroll.current) failed(error);
    } finally {
      setLoadingOlder(false);
    }
  }

  const syncScroll = useCallback(() => {
    const node = scroll.current;
    if (!node) return;
    if (follow.current && node.clientHeight > 0) node.scrollTop = node.scrollHeight;
    setAtLatest(atBottom(node));
  }, []);

  useLayoutEffect(() => {
    if (jump !== previousJump.current) {
      previousJump.current = jump;
      follow.current = true;
      anchor.current = null;
    }
    const node = scroll.current;
    const saved = anchor.current;
    if (node && saved) {
      const row = node.querySelector<HTMLElement>(`[data-seq="${saved.seq}"]`);
      if (row) node.scrollTop += row.getBoundingClientRect().top - saved.top;
      anchor.current = null;
    }
    syncScroll();
  }, [messages, jump, syncScroll]);

  useLayoutEffect(() => {
    const node = scroll.current;
    if (!node) return;
    const observer = new ResizeObserver(syncScroll);
    observer.observe(node);
    if (stack.current) observer.observe(stack.current);
    return () => observer.disconnect();
  }, [hasMessages, syncScroll]);

  useEffect(() => {
    const node = scroll.current;
    if (preview || !foreground || document.hidden || !document.hasFocus() ||
        !atLatest || !node || !atBottom(node) || !active.unread ||
        latest === undefined || latest <= readThrough.current) return;

    readThrough.current = latest;
    call("mark_read", { peer, through: latest }).then(refreshUnread).catch(error => {
      if (readThrough.current === latest) readThrough.current = 0;
      failed(error);
    });
  }, [active.unread, peer, latest, atLatest, foreground, refreshUnread, failed]);

  function jumpToLatest() {
    follow.current = true;
    syncScroll();
  }

  return <>
    <section className="conversation-body active-conversation" ref={scroll} aria-label="聊天内容" onScroll={e => {
      follow.current = atBottom(e.currentTarget);
      setAtLatest(follow.current);
    }}>
      {!hasMessages ? <div className="conversation-empty">
        <div className={`large-avatar ${avatarTone(peer)}`} aria-hidden="true">{initial(peerName)}</div>
        <h2>{peerName}</h2>
        {remark && <p className="conversation-original">原名：{active.displayName}</p>}
        <p>{active.members?.length ? "发送第一条群消息吧" : "双方添加好友后，就可以发送加密消息了。"}</p>
      </div> : <div className="message-stack" ref={stack}>
        {history.hasOlder && <button className="older" disabled={loadingOlder} onClick={() => void older()}>
          {loadingOlder ? "正在加载…" : "查看更早的消息"}
        </button>}
        {messages.map((message, index) => <div className="message-group" key={message.seq} data-seq={message.seq}>
          {(!index || day(message.at) !== day(messages[index - 1].at)) && <div className="conversation-meta">
            <span className="date-pill">{day(message.at)}</span>
          </div>}
          {message.state === "recalled" ? <div className="recalled-note">{message.body}</div> :
          <div className={`message-row ${message.mine ? "mine" : "theirs"}`}>
            <span className={`avatar message-avatar ${message.mine ? "avatar-self" : avatarTone(peer)}`}
              aria-hidden="true">{message.mine && avatar ? <img src={avatar} alt=""/> : initial(message.mine ? localName : active.members?.length ? message.author || message.body : peerName)}</span>
            <div className={`bubble-wrap ${message.mine ? "own-bubble-wrap" : ""}`}>
              {message.file ? <div className="message-bubble">{message.author && <span className="group-author">{message.author}</span>}<AttachmentCard gallery={messages} message={message} act={act} working={working.includes(message.file.id)}/></div> : actions.textBubble(message)}
              <div className="message-time">
                {clock(message.at)}
                {message.mine && !message.file && (
                  preview ? null :
                  message.state === "sent" ? <span title="中继已接收，尚无已读回执"><Check size={14}/>已发送</span> :
                  message.state === "expired" ? "未送达 · 已过期" :
                  sending.includes(message.seq) ? "发送中" :
                  <button onClick={() => void retry(message.seq)}>{active.members?.length ? "投递未完成 · 重试" : "未发送 · 重试"}</button>
                )}
              </div>
            </div>
          </div>}
        </div>)}
      </div>}
    </section>
    {actions.sheet}
    {!atLatest && <div className="jump-to-latest">
      <button className="older" onClick={jumpToLatest}><ChevronDown size={15}/>{active.unread ? active.unread + " 条未读消息" : "回到最新消息"}</button>
    </div>}
  </>;
}
