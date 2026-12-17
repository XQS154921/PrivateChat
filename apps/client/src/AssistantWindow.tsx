import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Bot, Send, Trash2 } from "lucide-react";
import { call, friendly } from "./api";

type Provider = { url: string; model: string };
function Configure({ done }: { done: (provider: Provider) => void }) {
  const [url, setUrl] = useState("");
  const [key, setKey] = useState("");
  const [model, setModel] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [hint, setHint] = useState("");
  const [saving, setSaving] = useState(false);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    setModels([]); setModel(""); setHint("");
    if (!url.trim() || !key.trim()) return;
    let live = true;
    const timer = setTimeout(() => {
      setHint("正在识别模型…");
      call<string[]>("ai_models", { url: url.trim(), key: key.trim() }).then(ids => {
        if (!live) return;
        setModels(ids);
        if (ids.length === 1) setModel(ids[0]);
        setHint(ids.length ? "已识别 " + ids.length + " 个模型，请使用支持对话的模型" : "没有返回模型，请手动填写");
      }).catch(e => { if (live) setHint(friendly(e) + "。无法列出模型时可手动填写。"); });
    }, 900);
    return () => { live = false; clearTimeout(timer); };
  }, [url, key, retry]);
  return <form className="settings-group ai-config" autoComplete="off" onSubmit={async e => {
    e.preventDefault();
    setSaving(true);
    try {
      const address = await call<string>("configure_ai", { url: url.trim(), key: key.trim(), model: model.trim() });
      done({ url: address, model: model.trim() });
    } catch (error) { setHint(friendly(error)); setSaving(false); }
  }}>
    <div><Bot size={24}/><strong>独立 AI 对话</strong></div>
    <p>仅此窗口的输入和最近 10 轮对话会发往你指定的服务。它不能读取其他聊天、联系人或附件。服务商可能保存内容，请勿发送敏感信息。</p>
    <label>接口地址<input required className="manage-input" type="url" placeholder="https://api.example.com/v1" value={url}
      spellCheck={false} autoCapitalize="none" onChange={e => { setUrl(e.target.value); setKey(""); }}/></label>
    <small>请先核对服务地址。填写 Key 后将自动向此地址查询模型列表。</small>
    <label>API Key<input className="manage-input" type="password" autoComplete="new-password" required disabled={!url.trim()}
      placeholder="仅在本次运行期间使用" value={key} onChange={e => setKey(e.target.value)}/></label>
    {hint && <small role="status">{hint}</small>}
    {models.length > 0 && <label>可用模型<select className="manage-input" value={models.includes(model) ? model : ""} onChange={e => setModel(e.target.value)}>
      <option value="">选择模型或手动输入</option>{models.map(id => <option key={id} value={id}>{id}</option>)}</select></label>}
    <label>模型名称<input required className="manage-input" value={model} onChange={e => setModel(e.target.value)} placeholder="可直接填写模型 ID"/></label>
    <div className="button-line">
      <button type="button" className="text-button" disabled={!key} onClick={() => setRetry(n => n + 1)}>重新识别</button>
      <button className="primary-button" disabled={!model.trim() || !key.trim() || saving}>开启独立对话</button>
    </div>
  </form>;
}

// Keep the assistant separate from chat views, drafts, export and the plugin context.
export function AssistantWindow({ visible, back, enabled }: {visible: boolean; back: () => void; enabled: (on: boolean) => void}) {
  const [provider, setProvider] = useState<Provider>();
  const [turns, setTurns] = useState<{ mine: boolean; text: string }[]>([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [clear, setClear] = useState<"disable" | "clear">();
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => { if (visible) end.current?.scrollIntoView({ block: "end" }); else setClear(undefined); }, [visible, turns, busy]);
  if (!visible) return null;
  async function send() {
    const text = draft.trim();
    if (busy || !text) return;
    setBusy(true); setDraft(""); setError("");
    setTurns(old => [...old, { mine: true, text }]);
    try {
      const answer = await call<string>("ask_ai", { text });
      setTurns(old => [...old, { mine: false, text: answer }]);
    } catch (e) {
      setError(friendly(e)); setDraft(text); setTurns(old => old.slice(0, -1));
    } finally { setBusy(false); }
  }
  async function reset() {
    try {
      await call("clear_ai", { disable: clear === "disable" });
      setTurns([]); setDraft(""); setError(""); setClear(undefined);
      if (clear === "disable") { setProvider(undefined); enabled(false); back(); }
    } catch (e) { setError(friendly(e)); }
  }
  return <div className={"settings-content manage" + (provider ? " ai-space" : "")}>
    <header><button className="icon-button" aria-label="返回设置" onClick={back}><ArrowLeft/></button>
      <h1 id="dialog-title">AI 对话</h1>
      {provider && <button className="text-button" disabled={busy} onClick={() => setClear("disable")}>关闭 AI</button>}
    </header>
    {provider ? <>
      <div className="ai-endpoint"><div><b>{provider.model}</b><small>{provider.url}</small></div>
        <button disabled={busy} className="icon-button" aria-label="清空 AI 对话" onClick={() => setClear("clear")}><Trash2 size={18}/></button></div>
      {clear ? <div className="settings-group remove-panel"><p>{clear === "disable" ? "关闭后会清除本机内存中的 Key 和 AI 对话。" : "将清空本机的 AI 对话和后续请求的上下文。"}服务商保留的副本不受影响。</p>
        <div className="button-line"><button className="secondary-button" onClick={() => setClear(undefined)}>取消</button>
        <button className="danger-action" onClick={() => void reset()}>{clear === "disable" ? "确认关闭" : "确认清空"}</button></div></div> : <>
        <section className="ai-scroll" aria-label="独立 AI 对话">
          <p>仅向上方服务发送这里的文字及最近 10 轮对话。退出应用进程后本机不保留记录和 Key。</p>
          {turns.map((t,i) => <div key={i} className={"ai-turn" + (t.mine ? " mine" : "")}>{t.text}</div>)}
          {busy && <p>等待模型回复…</p>}<div ref={end}/>
        </section>
        <form className="ai-compose" onSubmit={e => { e.preventDefault(); void send(); }}>
          <textarea className="manage-input" value={draft} disabled={busy} onChange={e => setDraft(e.target.value)} placeholder="只发送到此 AI 对话" rows={2}/>
          <button className="primary-button" disabled={busy || !draft.trim()}><Send size={16}/>发送</button>
        </form>
      </>}
      {error && <p role="alert" className="form-error">{error}</p>}
    </> : <Configure done={next => { setProvider(next); enabled(true); }}/>}
  </div>;
}
