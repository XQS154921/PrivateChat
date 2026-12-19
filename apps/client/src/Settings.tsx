import { useEffect, useState } from "react";
import { ArrowLeft, Bell, ChevronRight, ExternalLink, Github, Palette, Puzzle, Server, Bot, ShieldCheck } from "lucide-react";
import { call, friendly, preview, type Snapshot } from "./api";
import { UpdatePanel } from "./UpdatePanel";
import { initial } from "./avatar";
import { ExportChat, type useChatExport } from "./ChatTools";
import { remarkFor, type ContactRemarks } from "./contactRemarks";
import { version } from "../package.json";

const project = "https://github.com/XQS154921/PrivateChat";
function NotificationSettings() {
  const [status, setStatus] = useState("正在检查权限…");
  const [background, setBackground] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    void call<boolean>("background_messages").then(value => {
      if (live) setBackground(value);
    }).catch(() => {});
    function check() {
      if (document.hidden) return;
      void call<boolean>("message_notifications", { openSettings: false })
        .then(enabled => { if (live) setStatus(enabled ? "已开启 · 点击调整声音和横幅" : "点击允许通知并开启横幅或悬浮提醒"); })
        .catch(() => { if (live) setStatus("查看系统通知权限"); });
    }
    check();
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      live = false;
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, []);
  return <><button className="settings-row" onClick={() => {
    void call("message_notifications", { openSettings: true }).catch(e => setStatus(friendly(e)));
  }}><Bell size={20}/><span>消息通知<small>{status}</small></span><ChevronRight size={18}/></button>
    {background !== null && <button className="settings-row" role="switch" aria-checked={background}
      onClick={() => void call<boolean>("background_messages", { enabled: !background })
        .then(setBackground).catch(e => setStatus(friendly(e)))}>
      <Server size={20}/><span>后台收信<small>退到后台时保持收信，会增加耗电。文件传输独立运行。</small></span>
      <strong>{background ? "已开启" : "已关闭"}</strong>
    </button>}</>;
}

export function Settings({ snapshot, remarks, avatar, history, back, customize, plugins, connect, edit, offline, refresh, refreshing, admin, ai, aiEnabled }: {
  admin: () => void; ai: () => void; aiEnabled: boolean;
  snapshot: Snapshot;
  remarks: ContactRemarks;
  avatar: string;
  history: ReturnType<typeof useChatExport>;
  back: () => void;
  customize: () => void;
  plugins: () => void;
  connect: () => void;
  edit: () => void;
  offline: boolean;
  refresh: () => void;
  refreshing: boolean;
}) {
  const [selected, setSelected] = useState("");
  const contact = snapshot.contacts.find(c => c.mailboxId === selected);
  const [error, setError] = useState("");
  return <div className="settings-content">
    <header>
      <button className="icon-button" aria-label="返回" onClick={back}><ArrowLeft size={22}/></button>
      <h1 id="dialog-title">设置</h1>
    </header>
    <section className="settings-group">
      <button className="settings-identity" onClick={snapshot.mailboxId ? edit : connect}>
        <span className="profile-avatar">{avatar ? <img src={avatar} alt="我的头像"/> : initial(snapshot.displayName ?? "我")}</span>
        <span><strong>{snapshot.displayName ?? "本机设备"}</strong><small>{snapshot.mailboxId ? "编辑个人资料" : "连接服务器后创建个人资料"}</small></span>
        <ChevronRight size={18}/>
      </button>
      <button className="settings-row appearance-entry" onClick={customize}>
        <Palette size={20}/><span>个性化<small>头像、外观、主题色与聊天背景</small></span><ChevronRight size={18}/>
      </button>
      {!preview && /Android/i.test(navigator.userAgent) && <NotificationSettings/>}
      <button className="settings-row" onClick={plugins}>
        <Puzzle size={20}/><span>插件管理<small>导入模板，管理聊天工具</small></span><ChevronRight size={18}/>
      </button>
      <button className="settings-row" onClick={ai}><Bot size={20}/><span>AI 对话<small>{aiEnabled ? "进入独立对话" : "已关闭 · 可选的独立对话窗口"}</small></span><ChevronRight size={18}/></button>
    </section>
    <h2>中继服务器</h2>
    <section className="settings-group">
      <div className="settings-row"><Server size={20}/>
        <span>{snapshot.mailboxId ? (offline ? "连接中断 · 正在重试" : "已配置") : "尚未连接"}
          <small>{snapshot.relayUrl ?? "首次连接需要填写服务器地址"}</small>
          {snapshot.mailboxId && <small>此设备身份已绑定该中继</small>}
          {snapshot.pending > 0 && <small>{snapshot.pending} 条密文等待核验</small>}
        </span>
        {snapshot.mailboxId ? <button className="secondary-button" disabled={refreshing} onClick={refresh}>
          {refreshing ? "检查中…" : "检查连接"}
        </button> : <button className="primary-button" onClick={connect}>连接</button>}
      </div>
      {snapshot.mailboxId && <button className="settings-row" onClick={admin}>
        <ShieldCheck size={20}/><span>服务器管理<small>用管理密码登录，查看和移除成员</small></span><ChevronRight size={18}/>
      </button>}
    </section>
    <h2>导出聊天记录</h2>
    <section className="settings-group settings-select">
      <select aria-label="选择要导出的会话" value={selected} onChange={e => setSelected(e.target.value)}
        disabled={!snapshot.contacts.length || history.running}>
        <option value="">{snapshot.contacts.length ? "请选择一个会话" : "暂无会话"}</option>
        {snapshot.contacts.map(c => {
          const alias = remarkFor(remarks, c.mailboxId);
          return <option value={c.mailboxId} key={c.mailboxId}>{alias ? `${alias}（原名：${c.displayName}）` : c.displayName} · {c.mailboxId.slice(0,8)}</option>;
        })}
      </select>
      {contact && <ExportChat contact={contact} history={history} remark={remarkFor(remarks, contact.mailboxId)}/>}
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
      <UpdatePanel/>
      <div className="settings-version"><span>客户端版本</span><strong>{version}</strong></div>
    </section>
    <p>同一服务器的成员可以看到你的昵称、设备地址和在线状态。身份凭证和聊天记录仅保存在本机。导出包用于阅读，不能恢复设备身份。卸载应用会丢失本机数据。</p>
  </div>;
}
