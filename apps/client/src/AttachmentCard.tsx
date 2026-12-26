import { PictureButton } from "./Picture";
import { FileLock2, Image, Pause, Download, Trash2, ArrowDownToLine } from "lucide-react";
import { size, type Message, type FileView } from "./api";

const labels: Record<FileView["state"], string> = {
  excluded: "备份未包含原文件", offered: "等待接收", partial: "接收已暂停", saved: "已保存，待确认", received: "已存到本机",
  staged: "待发送", sent: "已发至中继", expired: "发送已过期", revoked: "已撤销", gone: "已撤销或过期",
};
export type Action = "install_pack" | "transfer" | "pause" | "export_file" | "revoke" | "preview_image";
export function canPreview(message: Message) {
  const file = message.file;
  return !!file?.image && file.size <= 32*1024*1024 &&
    (file.thumbnail || ["received", "saved"].includes(file.state) || (message.mine && !["excluded","revoked"].includes(file.state)));
}
export function AttachmentCard({ message, act, working, gallery }: { gallery: Message[]; message: Message; act: (name: Action, file: FileView, gallery?: Message[]) => void; working: boolean }) {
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
    : file.thumbnail && file.state === "offered" ? "缩略图 · 原图未下载" : labels[file.state];
  const Icon = file.image ? Image : FileLock2;
  return <div className="attachment">
    {canPreview(message) &&
      <PictureButton key={file.id + (file.thumbnail ? "-thumb" : "-local")} id={file.id} name={message.body} onOpen={() => act("preview_image", file, gallery)}/>}
    <div className="file-info"><span><Icon size={23} /></span><div><strong>{message.body}</strong>
      <small>{(active || file.state === "partial") && !completed && `${size(bytes)} / `}{size(file.size)} · {status}{message.mine && file.recipients > 1 ? ` · ${file.recipients} 人` : ""}</small></div>
    </div>
    {active && <progress value={bytes} max={file.size} aria-label={status} />}
    <div className="file-actions">
      {active && <button onClick={() => act("pause", file)}><Pause size={14}/>暂停</button>}
      {!active && canTransfer && <button onClick={() => act("transfer", file)}><Download size={14}/>{file.state === "offered" ? (file.thumbnail ? "下载原图" : "接收") : file.state === "saved" ? "重试确认" : "继续传输"}</button>}
      {!active && completed && <>
        {file.image && file.size <= 32 * 1024 * 1024 && <button onClick={() => act("preview_image", file, gallery)}>查看图片</button>}
        {/\.pc(skin|bubble)$/i.test(message.body) && file.size<=1600000 && <button onClick={()=>act("install_pack",file)}>预览并安装</button>}
        <button onClick={() => act("export_file", file)}><ArrowDownToLine size={14}/>另存为</button>
      </>}
      {!active && message.mine && !["excluded","revoked"].includes(file.state) && <button className="danger-link" onClick={() => act("revoke", file)}><Trash2 size={14}/>撤销</button>}
    </div>
  </div>;
}
