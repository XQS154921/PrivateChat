import { useEffect, useImperativeHandle, useRef, useState, type RefObject } from "react";
import { CheckCircle2, Circle, Copy, ListChecks, Quote, Trash2, Undo2, X } from "lucide-react";
import { call, preview, type Message } from "./api";

export type TextControls = {
  menuRef: RefObject<{ back: () => boolean } | null>;
  quote: (message: Message) => void;
  changed: (seqs: number[], recall: boolean) => void;
  notice: (s: string) => void;
};
export function useTextActions(messages: Message[], peer: string, controls: TextControls, failed: (e: unknown) => void) {
  const [menu, setMenu] = useState<number>();
  const [multi, setMulti] = useState<number[]>();
  const [confirm, setConfirm] = useState<"recall" | "hide">();
  const [busy, setBusy] = useState(false);
  const press = useRef<{timer: number; x: number; y: number} | null>(null);
  const current = messages.find(m => m.seq === menu);
  const selection = multi ? messages.filter(m => multi.includes(m.seq) && !m.file && m.state !== "recalled") : current ? [current] : [];
  const canRecall = !peer.startsWith("group:") && current?.mine && (current.state === "sent" || preview);
  function cancelPress() {
    if (press.current) window.clearTimeout(press.current.timer);
    press.current = null;
  }
  useEffect(() => cancelPress, []);
  function close() {
    setConfirm(undefined); setMenu(undefined); setMulti(undefined);
  }
  function back() {
    if (!confirm && !current && !multi) return false;
    if (!busy) {
      if (confirm) setConfirm(undefined); else close();
    }
    return true;
  }
  useImperativeHandle(controls.menuRef, () => ({ back }));
  async function copy() {
    try {
      await navigator.clipboard.writeText(selection.map(m => m.body).join("\n"));
      controls.notice("已复制"); close();
    } catch { failed("复制失败，请检查剪贴板权限"); }
  }
  async function apply() {
    if (!selection.length || busy || !confirm) return;
    const seqs = selection.map(m => m.seq);
    const recall = confirm === "recall";
    setBusy(true);
    try {
      if (!preview) {
        if (recall) await call("recall_text", { peer, seq: seqs[0] });
        else await call("hide_text", { peer, seqs });
      }
      controls.changed(seqs, recall);
      controls.notice(recall ? "已向对方发送撤回请求" : "已从本机删除");
      close();
    } catch (e) { failed(e); } finally { setBusy(false); }
  }
  function toggle(seq: number) {
    if (!multi) return;
    if (multi.includes(seq)) setMulti(multi.filter(n => n !== seq));
    else if (multi.length < 100) setMulti([...multi,seq]);
    else controls.notice("一次最多选择 100 条");
  }
  function textBubble(m: Message) {
    const split = !m.mine && peer.startsWith("group:") ? m.body.indexOf("\n") : -1;
    const text = m.body.slice(split + 1);
    const [line, ...body] = text.split("\n");
    const quoted = line.startsWith("> ") && body.length > 0;
    return <button type="button" className="message-bubble text-bubble" aria-pressed={multi ? multi.includes(m.seq) : undefined}
      onContextMenu={e => { e.preventDefault(); cancelPress(); if (!multi) setMenu(m.seq); }}
      onPointerDown={e => {
        if (multi || e.button !== 0) return;
        cancelPress();
        press.current = { x:e.clientX, y:e.clientY, timer:window.setTimeout(() => { setMenu(m.seq); cancelPress(); },480) };
      }}
      onPointerMove={e => { const p = press.current; if (p && Math.hypot(p.x - e.clientX, p.y - e.clientY)>9) cancelPress(); }}
      onPointerCancel={cancelPress} onPointerUp={cancelPress} onPointerLeave={cancelPress}
      onClick={e => { if (multi) toggle(m.seq); else if (e.detail === 0) setMenu(m.seq); }}>
      {multi && (multi.includes(m.seq) ? <CheckCircle2 size={17}/> : <Circle size={17}/>)}
      {split >= 0 && <span className="group-author">{m.body.slice(0, split)}</span>}
      {quoted ? <><span className="quoted-text">{line.slice(2)}</span>{body.join("\n")}</> : text}
    </button>;
  }
  const sheet = <>
    {multi && <div className="multi-bar"><button onClick={close}>取消</button><b>已选 {selection.length} 条</b>
      <button disabled={!selection.length} onClick={() => void copy()}>复制</button>
      <button disabled={!selection.length} className="text-danger" onClick={() => setConfirm("hide")}>删除</button></div>}
    {(current || confirm) && <div className="modal-backdrop action-shade" onClick={e => { if (e.target===e.currentTarget) back(); }}>
      <section className="dialog action-panel" role="dialog" aria-modal="true" aria-label="消息操作" onKeyDown={e => {if (e.key==="Escape") back();}}>
        {confirm ? <>
          <strong>{confirm === "recall" ? "撤回这条消息？" : "仅从本机删除 " + selection.length + " 条文字？"}</strong>
          <p>{confirm === "recall" ? "对方需要使用支持撤回的版本并联网同步。已读内容、引用和已保存的副本无法收回。" : "对方的聊天记录不会改变。此操作无法撤销。"}</p>
          <div className="button-line"><button autoFocus className="secondary-button" disabled={busy} onClick={back}>取消</button>
            <button className="danger-action" disabled={busy || !selection.length || (confirm==="recall" && !canRecall)} onClick={() => void apply()}>{busy ? "处理中…" : confirm==="recall" ? "确认撤回" : "确认删除"}</button></div>
        </> : current && <>
          <div className="text-excerpt"><span>{current.body}</span><button autoFocus className="icon-button" aria-label="关闭消息菜单" onClick={close}><X size={17}/></button></div>
          <div className="text-options">
            <button onClick={() => void copy()}><Copy/>复制</button>
            <button onClick={() => { controls.quote(current); close(); }}><Quote/>引用</button>
            <button onClick={() => { setMulti([current.seq]); setMenu(undefined); }}><ListChecks/>多选</button>
            {canRecall && <button onClick={() => setConfirm("recall")}><Undo2/>撤回</button>}
            <button className="text-danger" onClick={() => setConfirm("hide")}><Trash2/>删除</button>
          </div>
        </>}
      </section>
    </div>}
  </>;
  return { textBubble, sheet };
}
