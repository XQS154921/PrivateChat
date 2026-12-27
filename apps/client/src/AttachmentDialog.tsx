import { PictureButton, PictureViewer, type Gallery } from "./Picture";
import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { FileLock2, Image, Plus, Send, X } from "lucide-react";
import { avatarTone, initial } from "./avatar";
import { call, friendly, type Contact } from "./api";
import { remarkFor, type ContactRemarks } from "./contactRemarks";

export type AttachmentMode = "image" | "file";

type Selection = { id: number; name: string; error?: string };
export type AttachmentDialogHandle = { close: () => void };
type Props = {
  ref: Ref<AttachmentDialogHandle>;
  mode: AttachmentMode;
  peer: string;
  contacts: Contact[];
  room?: Contact;
  remarks: ContactRemarks;
  onClose: () => void;
  onEnqueued: (id: string) => void;
};

export function AttachmentDialog({ ref, mode, peer, contacts, room, remarks, onClose, onEnqueued }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const operation = useRef(false);
  const [phase, setPhase] = useState<"choosing" | "staging" | null>(null);
  const [files, setFiles] = useState<Selection[]>([]);
  const [picture, setPicture] = useState<Gallery | null>(null);
  const [targets, setTargets] = useState([peer]);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const image = mode === "image";
  const ItemIcon = image ? Image : FileLock2;
  const group = peer.startsWith("group:");
  const [initialRoster] = useState(room?.memberIds?.join(","));
  const changed = group && (!room || initialRoster!==room.memberIds?.join(","));
  const recipients = changed ? [] : group ? [peer] : contacts.filter(contact => image ? contact.mailboxId === peer : targets.includes(contact.mailboxId)).map(contact => contact.mailboxId);

  useEffect(() => {
    const node = dialog.current;
    node?.showModal();
    return () => node?.close();
  }, []);

  function discard(ids: number[]) {
    if (ids.length) void call("discard_attachments", { ids }).catch(() => undefined);
  }

  function view(id: number) {
    if (!operation.current) setPicture({ id, ids: files.map(f => f.id) });
  }

  function close() {
    if (picture) { setPicture(null); return; }
    if (operation.current) return;
    discard(files.map(file => file.id));
    onClose();
  }

  useImperativeHandle(ref, () => ({ close }));

  async function choose() {
    if (operation.current) return;
    operation.current = true;
    setPhase("choosing");
    setError("");
    try {
      const selected = await call<Selection[]>("choose_attachments", { image, selected: files.map(file => file.id) });
      setFiles(current => [...current, ...selected]);
    } catch (cause) {
      setError(friendly(cause));
    } finally {
      setPhase(null);
      operation.current = false;
    }
  }

  async function send() {
    if (operation.current || !files.length || !recipients.length) return;
    operation.current = true;
    setPhase("staging");
    setError("");
    let enqueued = 0;
    try {
      for (const [index, file] of files.entries()) {
        setStatus(`正在加密 ${index + 1}/${files.length}：${file.name}`);
        setFiles(current => current.map(item => item.id === file.id ? { ...item, error: undefined } : item));
        let id: string;
        try {
          id = await call<string>("stage_attachment", { id: file.id, peers: recipients });
        } catch (cause) {
          setFiles(current => current.map(item => item.id === file.id ? { ...item, error: friendly(cause) } : item));
          continue;
        }
        enqueued += 1;
        setFiles(current => current.filter(item => item.id !== file.id));
        onEnqueued(id);
      }

      if (enqueued === files.length) {
        onClose();
      } else {
        setStatus(enqueued ? `已加入发送队列 ${enqueued} 项，剩余附件可重试或移除。` : "未能加密所选附件，请查看各项原因。");
      }
    } finally {
      setPhase(null);
      operation.current = false;
    }
  }

  return <dialog ref={dialog} className={picture ? "dialog attachment-dialog picture-dialog" : "dialog attachment-dialog"} aria-labelledby="attachment-dialog-title"
    onCancel={event => { event.preventDefault(); close(); }}>
    {picture ? <>
      <button id="attachment-dialog-title" className="secondary-button" onClick={close}>返回待发送列表</button>
      <PictureViewer gallery={picture}/>
    </> : <>
    <header className="dialog-head">
      <span className="dialog-icon"><ItemIcon size={20} aria-hidden="true"/></span>
      <div><h2 id="attachment-dialog-title">{image ? "发送图片" : "发送文件"}</h2><p>{group ? "发至「"+room?.displayName+"」 · "+Math.max(0,(room?.memberIds?.length??1)-1)+" 位受邀成员" : "可多选，确认后统一发送。"}</p></div>
      <button className="icon-button dialog-close" aria-label="关闭" disabled={!!phase} onClick={close}><X size={19} aria-hidden="true"/></button>
    </header>
    <div className="dialog-form attachment-draft">
      <section aria-label="附件清单">
        <div className="attachment-selection-head">
          <strong>{files.length ? `已选 ${files.length} 项` : "附件清单"}</strong>
          <button className="secondary-button" disabled={!!phase} onClick={() => void choose()}>
            <Plus size={16} aria-hidden="true"/>
            {phase === "choosing" ? "正在选择…" : files.length ? "继续添加" : image ? "选择图片" : "选择文件"}
          </button>
        </div>
        {files.length > 0 && <ul className="attachment-selection">
          {files.map(file => <li key={file.id}>
            {image ? <PictureButton id={file.id} name={file.name} disabled={!!phase} onOpen={() => void view(file.id)}/> :
              <ItemIcon size={17} aria-hidden="true"/>}
            <div><strong title={file.name}>{file.name}</strong>{file.error && <span className="attachment-file-error">{file.error}</span>}</div>
            <button className="icon-button" aria-label={`移除 ${file.name}`} disabled={!!phase} onClick={() => {
              setFiles(current => current.filter(item => item.id !== file.id));
              discard([file.id]);
            }}><X size={16} aria-hidden="true"/></button>
          </li>)}
        </ul>}
      </section>
      {!image && !group && <fieldset className="attachment-recipients" disabled={!!phase}>
        <legend>收件人</legend>
        <div className="recipient-list">
          {contacts.map(contact => {
            const alias = remarkFor(remarks, contact.mailboxId);
            const name = alias || contact.displayName;
            return <label className="recipient-row" key={contact.mailboxId}>
              <input type="checkbox" checked={targets.includes(contact.mailboxId)} onChange={event => {
                const checked = event.currentTarget.checked;
                setTargets(current => checked ? [...current, contact.mailboxId] : current.filter(id => id !== contact.mailboxId));
              }}/>
              <span className={`avatar ${avatarTone(contact.mailboxId)}`} aria-hidden="true">{initial(name)}</span>
              <span><strong>{name}</strong>{alias && <small>原名：{contact.displayName}</small>}</span>
            </label>;
          })}
        </div>
      </fieldset>}
      {changed && <p role="alert" className="form-error">群成员已变更，请关闭后重新选择。</p>}
      <p className="field-help">每项最多 10 GiB，附件会逐项加密。</p>
      {error && <p className="form-error" role="alert">{error}</p>}
      <div className="attachment-status" role="status">{status}</div>
      <div className="dialog-actions">
        <button className="secondary-button" disabled={!!phase} onClick={close}>取消</button>
        <button className="primary-button" disabled={!!phase || !files.length || !recipients.length} onClick={() => void send()}>
          <Send size={16} aria-hidden="true"/>{phase === "staging" ? "正在加密…" : files.length ? `发送 ${files.length} 项` : "发送"}
        </button>
      </div>
    </div>
    </>}
  </dialog>;
}
