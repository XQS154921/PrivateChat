import { useRef, useState } from "react";
import { Check, ImagePlus, Monitor, Moon, RotateCcw, Sun } from "lucide-react";
import { initial } from "../avatar";
import { accents, defaults, modes, prepareImage, wallpapers, type useAppearance } from "./preferences";

const keys = <T extends object>(object: T) => Object.keys(object) as (keyof T)[];
const symbols = { system: Monitor, light: Sun, dark: Moon };

export function AppearancePanel({ name, preferences, onClose }: {
  name: string;
  preferences: ReturnType<typeof useAppearance>;
  onClose: () => void;
}) {
  const { value, save, update } = preferences;
  const [error, setError] = useState("");
  const [processing, setProcessing] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const target = useRef<"avatar" | "photo">("avatar");

  function choose(kind: "avatar" | "photo") {
    target.current = kind;
    picker.current?.click();
  }

  async function pick(file: File) {
    const avatar = target.current === "avatar";
    setError("");
    setProcessing(true);
    try {
      const result = await prepareImage(file, avatar);
      if (picker.current) update(avatar ? { avatar: result } : { photo: result, wallpaper: "photo" });
    } catch (e) {
      setError(e instanceof Error && !(e instanceof DOMException) ? e.message : "图片无法读取，请换一张重试。");
    } finally {
      setProcessing(false);
    }
  }

  function commit() {
    try {
      save();
      onClose();
    } catch {
      setError("本机存储空间不足或不可用，未能保存。请尝试换一张小图。");
    }
  }

  return <>
    <div className="appearance-body">
      <input hidden type="file" ref={picker} accept="image/jpeg,image/png,image/webp" onChange={event => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = "";
        if (file) void pick(file);
      }}/>
      <div className="appearance-preview" aria-label="聊天预览">
        <span className="message-bubble">周末去看海吗？</span>
        <div className="message-row mine">
          <span className="avatar message-avatar avatar-self">
            {value.avatar ? <img src={value.avatar} alt="头像预览"/> : initial(name)}
          </span>
          <span className="message-bubble">好呀，周六见！</span>
        </div>
      </div>
      <div className="appearance-row">
        <strong>我的头像</strong>
        {value.avatar && <button className="appearance-link" disabled={processing}
          onClick={() => update({ avatar: "" })}>移除头像</button>}
        <button className="secondary-button" disabled={processing} onClick={() => choose("avatar")}>更换头像</button>
      </div>
      <fieldset>
        <legend>外观</legend>
        <div className="mode-options">
          {keys(modes).map(mode => {
            const Icon = symbols[mode];
            return <button key={mode} aria-pressed={value.mode === mode} onClick={() => update({ mode })}>
              <Icon size={16}/>{modes[mode]}
            </button>;
          })}
        </div>
      </fieldset>
      <fieldset>
        <legend>主题色 · {accents[value.accent][0]}</legend>
        <div className="accent-options">
          {keys(accents).map(accent => {
            const [label, color] = accents[accent];
            return <button key={accent} aria-label={label} title={label} aria-pressed={value.accent === accent}
              onClick={() => update({ accent })}>
              <span style={{ backgroundColor: color }}>{value.accent === accent && <Check size={17}/>}</span>
            </button>;
          })}
        </div>
      </fieldset>
      <fieldset disabled={processing}>
        <legend>聊天背景</legend>
        <div className="wallpaper-options">
          {keys(wallpapers).map(wallpaper =>
            <button key={wallpaper} aria-pressed={value.wallpaper === wallpaper}
              onClick={() => update({ wallpaper, photo: "" })}>
              <span style={{ background: "var(--paper-" + wallpaper + ")" }}/>{wallpapers[wallpaper]}
            </button>)}
          <button aria-pressed={value.wallpaper === "photo"} onClick={() => choose("photo")}>
            <span><ImagePlus size={18}/></span>{value.photo ? "换图" : "相册"}
          </button>
        </div>
      </fieldset>
      {processing && <span role="status">正在处理图片…</span>}
    </div>
    <div className="appearance-footer">
      {error && <p className="form-error" role="alert">{error}</p>}
      <div className="dialog-actions">
        <button className="appearance-link" disabled={processing} onClick={() => { setError(""); update(defaults); }}>
          <RotateCcw size={14}/>恢复默认
        </button>
        <button className="secondary-button" onClick={onClose}>取消</button>
        <button className="primary-button" disabled={processing} onClick={commit}>保存</button>
      </div>
    </div>
  </>;
}
