import { useState } from "react";
import { Archive, ArrowLeft, ChevronRight, ExternalLink, Github, Palette, Puzzle, Server } from "lucide-react";
import { call, friendly, preview, type Snapshot } from "./api";
import { initial } from "./avatar";
import { version } from "../package.json";

const project = "https://github.com/XQS154921/PrivateChat";
type Summary = { chats: number; messages: number; files: number; skipped: number };

export function useChatExport() {
  const [includeFiles, setFiles] = useState(true);
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState("");
  const [error, setError] = useState("");
  async function save() {
    if (running) return;
    setRunning(true);
    setReport("");
    setError("");
    try {
      const result = await call<Summary | null>("export_chats", { includeFiles });
      if (result) setReport(`已导出 ${result.chats} 个会话、${result.messages} 条消息和 ${result.files} 个附件。` +
        (result.skipped ? `另有 ${result.skipped} 条附件消息仅保留文件名。` : "") + "解压后打开 index.html 阅读。");
    } catch (e) { setError(friendly(e)); }
    finally { setRunning(false); }
  }
  return { includeFiles, setFiles, save, running, report, error };
}

export function Settings({ snapshot, avatar, history, back, customize, plugins, connect }: {
  snapshot: Snapshot;
  avatar: string;
  history: ReturnType<typeof useChatExport>;
  back: () => void;
  customize: () => void;
  plugins: () => void;
  connect: () => void;
}) {
  const [error, setError] = useState("");
  return <div className="settings-content">
    <header>
      <button className="icon-button" aria-label="返回" onClick={back}><ArrowLeft size={22}/></button>
      <h1 id="dialog-title">设置</h1>
    </header>
    <section className="settings-group">
      <div className="settings-identity">
        <span className="profile-avatar">{avatar ? <img src={avatar} alt="我的头像"/> : initial(snapshot.displayName ?? "我")}</span>
        <div><strong>{snapshot.displayName ?? "本机设备"}</strong><small>{snapshot.relayUrl ?? "尚未连接服务器"}</small></div>
        {!snapshot.mailboxId && <button className="primary-button" onClick={connect}>连接</button>}
      </div>
      <button className="settings-row appearance-entry" onClick={customize}>
        <Palette size={20}/><span>个性化<small>头像、外观、主题色与聊天背景</small></span><ChevronRight size={18}/>
      </button>
      <button className="settings-row" onClick={plugins}>
        <Puzzle size={20}/><span>插件管理<small>导入模板，管理聊天工具</small></span><ChevronRight size={18}/>
      </button>
    </section>
    <h2>聊天记录</h2>
    <section className="settings-group settings-export">
      <label><input type="checkbox" checked={history.includeFiles} disabled={history.running}
        onChange={e => history.setFiles(e.target.checked)}/>包含本机已完整接收的附件</label>
      <p>全部会话将保存为未加密的 ZIP 文件，请妥善保管。未下载的附件和发送端已清理的文件仅保留文件名。</p>
      <button className="primary-button" disabled={history.running} onClick={history.save}>
        <Archive size={17}/>{history.running ? "正在导出…" : "导出全部聊天记录"}
      </button>
      {history.report && <p role="status">{history.report}</p>}
      {history.error && <p role="alert">{history.error}</p>}
    </section>
    <h2>设备与项目</h2>
    <section className="settings-group">
      <div className="settings-row"><Server size={20}/><span>设备邮箱 ID<small>{snapshot.mailboxId ?? "尚未创建"}</small></span></div>
      <a className="settings-row" href={project} target="_blank" rel="noreferrer" onClick={e => {
        if (!preview) {
          e.preventDefault();
          void call("open_project").catch(e => setError(friendly(e)));
        }
      }}><Github size={20}/><span>GitHub 项目<small>{project}</small></span><ExternalLink size={17}/></a>
      {error && <p role="alert">{error}</p>}
      <div className="settings-version"><span>客户端版本</span><strong>{version}</strong></div>
    </section>
    <p>同一服务器的成员可以看到你的昵称、设备地址和在线状态。身份凭证和聊天记录仅保存在本机。导出包用于阅读，不能恢复设备身份。卸载应用会丢失本机数据。</p>
  </div>;
}
