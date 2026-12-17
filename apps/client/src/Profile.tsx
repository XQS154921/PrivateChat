import { useRef, useState } from "react";
import { prepareImage } from "./appearance/preferences";
import { friendly } from "./api";
import { initial } from "./avatar";

export function Profile({ name, avatar, save, close }: {
  name: string; avatar: string; save: (name: string, avatar: string) => Promise<void>; close: () => void;
}) {
  const [draft, setDraft] = useState(name);
  const [photo, setPhoto] = useState(avatar);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const picker = useRef<HTMLInputElement>(null);
  async function run(task: () => Promise<void>) {
    setError(""); setWorking(true);
    try { await task(); }
    catch (e) { setError(e instanceof DOMException ? "无法处理图片，请换一张重试" : friendly(e)); }
    finally { setWorking(false); }
  }
  return <form className="dialog-form profile-editor" onSubmit={e => {
    e.preventDefault();
    if (!working && draft.trim()) void run(() => save(draft.trim(), photo));
  }}>
    <div className="profile-photo">
      <span className="profile-avatar">{photo ? <img src={photo} alt="我的头像"/> : initial(draft.trim() || "我")}</span>
      <input ref={picker} hidden type="file" accept="image/jpeg,image/png,image/webp" onChange={event => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = "";
        if (file) void run(async () => setPhoto(await prepareImage(file,true)));
      }}/>
      <button type="button" disabled={working} className="secondary-button" onClick={() => picker.current?.click()}>更换头像</button>
      {photo && <button type="button" disabled={working} className="text-button" onClick={() => setPhoto("")}>移除头像</button>}
    </div>
    <label>昵称<input required disabled={working} value={draft} maxLength={48} onChange={event => setDraft(event.target.value)}/></label>
    <p className="field-help">昵称会在下次连接时更新到服务器成员列表。头像仅在本机显示，好友备注和设备身份保持不变。</p>
    {error && <p className="form-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="secondary-button" onClick={close}>取消</button>
      <button className="primary-button" disabled={working || !draft.trim()}>保存</button>
    </div>
  </form>;
}
