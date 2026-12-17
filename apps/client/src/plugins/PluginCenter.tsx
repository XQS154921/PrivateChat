import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { ArrowLeft, FilePlus2, Puzzle, Settings2, Trash2, X } from "lucide-react";
import { friendly } from "../api";
import { builtins, type DraftAction } from "./registry";
import { importPlugin, loadLibrary, maxPluginBytes, saveLibrary, type Library } from "./library";
import "./plugins.css";

export type PluginEntry = "tools" | "manage";
export type PluginHandle = { back: () => void };
type Props = {
  ref: Ref<PluginHandle>;
  entry: PluginEntry;
  onClose: () => void;
  onAction: (action: DraftAction) => void;
};

const titles = { tools: "聊天工具", manage: "插件管理", install: "导入插件" };
const example = JSON.stringify({
  apiVersion: 1, id: "meet-up", name: "约时间", version: "1.0",
  description: "询问见面时间和地点，或给约定加上时间戳。",
  actions: [
    { label: "时间", insert: "你今天几点方便？" },
    { label: "地点", insert: "我们在哪里见面？" },
    { label: "加时间戳", template: "【{{date}} {{time}}】{{text}}" },
  ],
}, null, 2);

export function PluginCenter({ ref, entry, onClose, onAction }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [page, setPage] = useState<keyof typeof titles>(entry);
  const [{ library, error }, setState] = useState(loadLibrary);
  const [source, setSource] = useState("");
  const [removeId, setRemoveId] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const fileRequest = useRef(0);
  const all = [...builtins, ...library.installed];
  const enabled = all.filter(plugin => !library.disabled.includes(plugin.id));

  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);

  function show(next: keyof typeof titles) {
    fileRequest.current++;
    setReading(false);
    setPage(next);
    setRemoveId(null);
    setState({ library });
    dialog.current?.scrollTo(0, 0);
  }

  function back() {
    if (removeId) setRemoveId(null);
    else if (page === "install") show("manage");
    else if (page !== entry) show(entry);
    else onClose();
  }
  useImperativeHandle(ref, () => ({ back }));

  function update(next: Library) {
    try {
      saveLibrary(next);
      setState({ library: next });
      setRemoveId(null);
      return true;
    } catch (cause) {
      setState({ library, error: friendly(cause) });
      return false;
    }
  }

  function toggle(id: string, checked: boolean) {
    const disabled = checked ? library.disabled.filter(item => item !== id) : [...library.disabled, id];
    update({ ...library, disabled });
  }

  async function readFile(file: File) {
    const request = ++fileRequest.current;
    setReading(true);
    setSource("");
    setState({ library });
    try {
      if (file.size > maxPluginBytes) throw new Error("插件文件不能超过 64 KiB。");
      const text = await file.text();
      if (request === fileRequest.current) setSource(text);
    } catch (cause) {
      if (request === fileRequest.current) setState({ library, error: friendly(cause) });
    } finally {
      if (request === fileRequest.current) setReading(false);
    }
  }

  function install() {
    try {
      const plugin = importPlugin(source, library.installed);
      if (update({ ...library, installed: [...library.installed, plugin] })) {
        setSource("");
        setPage("manage");
      }
    } catch (cause) {
      setState({ library, error: friendly(cause) });
    }
  }

  return <dialog ref={dialog} className="dialog plugin-center" aria-labelledby="plugin-title"
    onCancel={event => { event.preventDefault(); back(); }}>
    <header className="dialog-head">
      {page !== entry ? <button className="icon-button" aria-label="返回上一级" onClick={back}>
        <ArrowLeft size={20} aria-hidden="true"/>
      </button> : <span className="dialog-icon"><Puzzle size={20} aria-hidden="true"/></span>}
      <h2 id="plugin-title">{titles[page]}</h2>
      <button className="icon-button dialog-close" aria-label="关闭" onClick={onClose}><X size={20} aria-hidden="true"/></button>
    </header>
    <div className="plugin-content">
      {page === "tools" && <>
        {enabled.length === 0 && <p>暂无可用工具，请在插件管理中启用。</p>}
        {enabled.map(plugin => <section key={plugin.id} className="plugin-section">
          <h3>{plugin.name}</h3>
          <p>{plugin.description}</p>
          <div className="plugin-options">
            {plugin.actions.map(action => <button key={action.label} className="secondary-button" onClick={() => {
              try {
                onAction(action);
              } catch (cause) {
                setState({ library, error: friendly(cause) });
              }
            }}>{action.label}</button>)}
          </div>
        </section>)}
        <button className="text-button" onClick={() => show("manage")}>
          <Settings2 size={16} aria-hidden="true"/>管理插件
        </button>
      </>}
      {page === "manage" && <>
        <div className="plugin-summary">
          <span>本机已启用 {enabled.length} / {all.length}</span>
          <button className="secondary-button" onClick={() => show("install")}><FilePlus2 size={17} aria-hidden="true"/>导入插件</button>
        </div>
        {all.map(plugin => <section className="plugin-section" key={plugin.id}>
          <div className="plugin-summary">
            <h3>{plugin.name}</h3>
            <button className="plugin-switch" role="switch" aria-label={plugin.name}
              aria-checked={!library.disabled.includes(plugin.id)}
              onClick={() => toggle(plugin.id, library.disabled.includes(plugin.id))}><span/></button>
          </div>
          <p>{plugin.description}</p>
          <div className="plugin-meta">
            <span>{builtins.includes(plugin) ? "内置" : "已导入"} · v{plugin.version}</span>
            {!builtins.includes(plugin) && (removeId === plugin.id ? <>
              <button className="text-button" onClick={() => setRemoveId(null)}>取消</button>
              <button className="plugin-remove" onClick={() => update({
                installed: library.installed.filter(item => item.id !== plugin.id),
                disabled: library.disabled.filter(id => id !== plugin.id),
              })}>确认移除</button>
            </> : <button className="plugin-remove" aria-label={`移除${plugin.name}`} onClick={() => setRemoveId(plugin.id)}>
              <Trash2 size={15} aria-hidden="true"/>移除
            </button>)}
          </div>
        </section>)}
      </>}
      {page === "install" && <>
        <p>选择 JSON 文件或粘贴内容，最多 64 KiB。点击「填入示例」可查看格式。</p>
        <input ref={input} hidden type="file" accept=".json,application/json" onChange={event => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = "";
          if (file) void readFile(file);
        }}/>
        <div className="plugin-options">
          <button className="secondary-button" disabled={reading} onClick={() => input.current?.click()}>选择文件</button>
          <button className="text-button" disabled={reading} onClick={() => { setState({ library }); setSource(example); }}>填入示例</button>
        </div>
        <p>模板可用 <code>{"{{date}}"}</code> 和 <code>{"{{time}}"}</code> 插入本机日期和时间。
          <code>{"{{text}}"}</code> 代表选中文字，未选择时使用整篇草稿。</p>
        <textarea aria-label="插件 JSON" value={source} placeholder="粘贴插件 JSON" rows={9}
          spellCheck={false} autoCapitalize="none" disabled={reading} onChange={event => { setState({ library }); setSource(event.target.value); }}/>
        <button className="primary-button" disabled={reading || !source.trim()} onClick={install}>导入并启用</button>
      </>}
      {error && <p role="alert">{error}</p>}
    </div>
  </dialog>;
}
