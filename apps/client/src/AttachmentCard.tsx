import { PictureButton } from "./Picture";
import { FileLock2, Image, Pause, Download, Trash2, ArrowDownToLine } from "lucide-react";
import { size, type Message, type FileView } from "./api";

const labels: Record<FileView["state"], string> = {
  offered: "等待接收", partial: "接收已暂停", saved: "已保存，待确认", received: "已存到本机",
  staged: "待发送", sent: "已发至中继", expired: "发送已过期", revoked: "已撤销", gone: "已撤销或过期",
};
export type Action = "transfer" | "pause" | "export_file" | "revoke" | "preview_image";
export function AttachmentCard({ message, act, working }: { message: Message; act: (name: Action, file: FileView) => void; working: boolean }) {
  const file = message.file!;
  const completed = file.state === "saved" || file.state === "received";
  const active = working || file.active;
  const canTransfer = ["offered", "partial", "staged", "saved"].includes(file.state);
  const bytes = Math.max(0, Math.min(file.progress, file.size));
  const percent = Math.min(99, Math.floor(bytes / Math.max(1, file.size) * 100));
  const status = active
    ? completed ? "已保存，正在确认" : bytes === file.size
      ? message.mine ? "正在投递" : "正在校验"
      : `${message.mine ? "发送" : "接收"} ${percent}%`
    : labels[file.state];
  const Icon = file.image ? Image : FileLock2;
  return <div className="attachment">
    {file.image && (completed || (message.mine && file.state !== "revoked")) && file.size <= 32*1024*1024 &&
      <PictureButton key={file.id} id={file.id} name={message.body} onOpen={() => act("preview_image", file)}/>}
    <div className="file-info"><span><Icon size={23} /></span><div><strong>{message.body}</strong>
      <small>{(active || file.state === "partial") && !completed && `${size(bytes)} / `}{size(file.size)} · {status}{message.mine && file.recipients > 1 ? ` · ${file.recipients} 人` : ""}</small></div>
    </div>
    {active && <progress value={bytes} max={file.size} aria-label={status} />}
    <div className="file-actions">
      {active && <button onClick={() => act("pause", file)}><Pause size={14}/>暂停</button>}
      {!active && canTransfer && <button onClick={() => act("transfer", file)}><Download size={14}/>{file.state === "offered" ? "接收" : file.state === "saved" ? "重试确认" : "继续传输"}</button>}
      {!active && completed && <>
        {file.image && file.size <= 32 * 1024 * 1024 && <button onClick={() => act("preview_image", file)}>查看图片</button>}
        <button onClick={() => act("export_file", file)}><ArrowDownToLine size={14}/>另存为</button>
      </>}
      {!active && message.mine && file.state !== "revoked" && <button className="danger-link" onClick={() => act("revoke", file)}><Trash2 size={14}/>撤销</button>}
    </div>
  </div>;
}
