import { useRef, useState } from "react";
import { Check, FileUp, Palette, Trash2 } from "lucide-react";
import { presets, validTheme, type Theme } from "./themes";
import type { useAppearance } from "./preferences";
import "./themes.css";

const serialize = (t: Theme) => JSON.stringify(t, null, 2);

export function ThemePicker({ preferences }: { preferences: ReturnType<typeof useAppearance> }) {
  const { value, update } = preferences;
  const file = useRef<HTMLInputElement>(null);
  const all = [...presets, ...value.custom];
  const selected = all.find(t => t.name === value.scene);
  const [source, setSource] = useState("");
  const [status, setStatus] = useState("");
  const [replace, setReplace] = useState("");
  const [editing, setEditing] = useState(false);

  function select(theme?: Theme) {
    update({ scene: theme?.name ?? "" });
    setStatus("");
    setEditing(false);
    setReplace("");
  }

  function load(text: string) {
    try {
      if (new Blob([text]).size > 8192) throw new Error();
      const theme: unknown = JSON.parse(text);
      if (!validTheme(theme)) throw new Error();
      if (presets.some(t => t.name === theme.name)) {
        setStatus("名称与内置主题重复，请修改 name 后重试。");
        setSource(text);
        setEditing(true);
        return;
      }
      const existing = value.custom.find(t => t.name === theme.name);
      if (existing && replace !== text) {
        setReplace(text);
        setSource(text);
        setEditing(true);
        setStatus("已有同名主题。修改 name 可另存，或点击替换后再保存。");
        return;
      }
      setReplace("");
      if (!existing && value.custom.length >= 24) {
        setStatus("最多保存 24 个主题，请先移除一个。");
        return;
      }
      update({ scene: theme.name, custom: [...value.custom.filter(t => t !== existing), theme] });
      setEditing(false);
      setStatus("已预览「" + theme.name + "」，点击保存后保留。");
    } catch {
      setStatus("格式有误，请检查 JSON、名称、三种六位色值及 6–90 秒的整数周期。");
    }
  }

  async function read(input: File) {
    if (input.size > 8192) return setStatus("文件不能超过 8 KB。");
    try {
      const text = await input.text();
      if (file.current) load(text);
    } catch { setStatus("无法读取文件，请重新选择。"); }
  }

  return <section className="themes" aria-label="动态主题">
    <div className="theme-line"><strong>动态主题</strong>
      <label><input type="checkbox" checked={value.motion}
        onChange={e => update({ motion: e.currentTarget.checked })}/>开启动效</label>
    </div>
    <div className="theme-grid">
      {[undefined, ...all].map(theme => {
        const name = theme?.name ?? "";
        const active = name === value.scene;
        return <button type="button" key={name} aria-pressed={active} onClick={() => select(theme)}>
          <span style={theme && { background: "linear-gradient(125deg," + theme.colors.join(",") + ")" }}>
            {active && <Check size={17}/>}
          </span>{name || "经典"}
        </button>;
      })}
    </div>
    <div className="theme-line">
      <input hidden ref={file} type="file" accept=".json,application/json" onChange={e => {
        const f = e.currentTarget.files?.[0];
        e.currentTarget.value = "";
        if (f) void read(f);
      }}/>
      <button className="appearance-link" onClick={() => file.current?.click()}><FileUp size={15}/>导入主题</button>
      <button className="appearance-link" aria-expanded={editing} onClick={() => {
        if (!editing) setSource(serialize(selected && value.custom.includes(selected) ? selected :
          { ...(selected ?? presets[0]), name: "我的主题" }));
        setEditing(!editing);
        setStatus("");
      }}><Palette size={15}/>{editing ? "收起" : "制作与导出"}</button>
      {selected && value.custom.includes(selected) && <button className="appearance-link" aria-label="移除主题"
        onClick={() => {
          update({ scene: "", custom: value.custom.filter(t => t !== selected) });
          setEditing(false);
          setStatus("保存后移除，取消可恢复。");
        }}><Trash2 size={16}/></button>}
    </div>
    {editing && <div className="theme-editor">
      <small>修改名称和三种颜色。动效可选 aurora、stars、petals、tide，周期为 6–90 秒。</small>
      <textarea aria-label="主题 JSON" value={source} spellCheck={false} maxLength={8192}
        onChange={e => { setReplace(""); setSource(e.currentTarget.value); }}/>
      <div className="theme-line">
        <button className="secondary-button" onClick={() => load(source)}>{replace && replace === source ? "替换同名主题" : "预览主题"}</button>
        <button className="appearance-link" onClick={async () => {
          try { await navigator.clipboard.writeText(source); setStatus("已复制，可另存为 .json 文件。"); }
          catch { setStatus("请手动选择并复制上方内容。"); }
        }}>复制 JSON</button>
        <a download="PrivateChat.theme.json" href={"data:application/json;charset=utf-8," + encodeURIComponent(source)}>下载</a>
      </div>
    </div>}
    {status && <small role="status">{status}</small>}
    <small className="motion-note">系统已启用减少动态效果，当前显示静态主题。</small>
  </section>;
}
