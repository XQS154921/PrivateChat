import { MessageCircle, Wallpaper, SlidersHorizontal, HardDrive, Info } from "lucide-react";
import "./settings-layout.css";
import { useEffect, useState } from "react";
import { ArrowLeft, Bell, ChevronRight, ExternalLink, Github, Palette, Puzzle, Server, Bot, ShieldCheck } from "lucide-react";
import { call, friendly, preview, type Snapshot } from "./api";
import { ProfileManager } from "./ProfileManager";
import { UpdatePanel } from "./UpdatePanel";
import { initial } from "./avatar";
import { ExportChat, type useChatExport } from "./ChatTools";
import { remarkFor, type ContactRemarks } from "./contactRemarks";
import { version } from "../package.json";

const project = "https://github.com/XQS154921/PrivateChat";
function NotificationSettings() {
  const windows = /Windows/i.test(navigator.userAgent);
  const [status, setStatus] = useState("正在检查权限…");
  const [reminder, setReminder] = useState("");
  const [options, setOptions] = useState<[boolean,boolean] | null>(null);
  const [saving, setSaving] = useState(false);
  async function changePreview(args: {enabled?:boolean; lockscreen?:boolean}) {
    setSaving(true);
    try { setOptions(await call<[boolean,boolean]>("notification_options",args)); }
    catch(e) { setStatus(friendly(e)); } finally { setSaving(false); }
  }
  const [background, setBackground] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    void call<[boolean,boolean]>("notification_options").then(v => { if (live) setOptions(v); })
      .catch(e => { if (live) setStatus(friendly(e)); });
    void call<boolean>("background_messages").then(value => {
      if (live) setBackground(value);
    }).catch(() => {});
    function check() {
      if (document.hidden) return;
      void call<boolean>("message_notifications", { openSettings: false })
        .then(enabled => { if (live) setStatus(windows ? "打开 Windows 通知设置，管理提示音和横幅" : enabled ? "提示音、振动与横幅" : "点击允许通知，设置提示音、振动和横幅"); })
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
    {options && <button className="settings-row" role="switch" aria-checked={options[0]} disabled={saving}
      onClick={() => void changePreview({enabled:!options[0]})}>
      <MessageCircle size={20}/><span>显示消息预览<small>{options[0] ? "新通知显示会话名称和最新消息" : "仅显示未读条数"}</small></span>
      <i className="setting-switch" aria-hidden="true"/>
    </button>}
    {!windows && options?.[0] && <button className="settings-row" role="switch" aria-checked={options[1]} disabled={saving}
      onClick={() => void changePreview({lockscreen:!options[1]})}>
      <ShieldCheck size={20}/><span>锁屏显示预览<small>关闭后新消息通知在锁屏时隐藏，受系统设置限制</small></span>
      <i className="setting-switch" aria-hidden="true"/>
    </button>}
    {background !== null && <button className="settings-row" role="switch" aria-checked={background}
      onClick={() => void call<boolean>("background_messages", { enabled: !background })
        .then(setBackground).catch(e => setStatus(friendly(e)))}>
      <SlidersHorizontal size={20}/><span>{windows ? "关闭窗口后留在托盘" : "后台收信"}<small>{windows ? "点击托盘图标恢复，右键退出" : "常驻通知，划掉应用后继续收信"}</small></span>
      <i className="setting-switch" aria-hidden="true"/>
    </button>}
    {!windows && background && <button className="settings-row" onClick={() => void call<boolean>("background_messages", {testReminder:true})
      .then(ok => setReminder(ok ? "已安排，15 秒后提醒。现在可划掉应用测试。" : "请允许消息通知并开启后台收信")).catch(e => setReminder(friendly(e)))}>
      <Bell size={20}/><span>启用铃声和振动并测试<small role="status">{reminder || "开启后 15 秒发送本机提醒"}</small></span>
    </button>}
    {!windows && background && <button className="settings-row" onClick={() => void call("background_messages", {manage:true}).catch(e => setStatus(friendly(e)))}>
      <ShieldCheck size={20}/><span>后台运行权限<small>管理自启动和后台活动权限</small></span><ChevronRight size={18}/>
    </button>}</>;
}

export function Settings({ snapshot, remarks, avatar, history, back, customize, plugins, connect, edit, offline, refresh, refreshing, admin, ai, aiEnabled }: {
  admin: () => void; ai: () => void; aiEnabled: boolean;
  snapshot: Snapshot;
  remarks: ContactRemarks;
  avatar: string;
  history: ReturnType<typeof useChatExport>;
  back: () => void;
  customize: (part:"skin"|"bubble"|"theme") => void;
  plugins: () => void;
  connect: () => void;
  edit: () => void;
  offline: boolean;
  refresh: () => void;
  refreshing: boolean;
}) {
  const tabs = [
    ["常用", SlidersHorizontal], ["通知", Bell], ["服务器", Server], ["数据", HardDrive], ["关于", Info],
  ] as const;
  const [tab, setTab] = useState(() => Math.min(4, Math.max(0, Number(sessionStorage.getItem("settings.tab")) || 0)));
  const selectTab = (index: number) => {
    setTab(index);
    sessionStorage.setItem("settings.tab", String(index));
  };
  const [selected, setSelected] = useState("");
  const contact = snapshot.contacts.find(c => c.mailboxId === selected);
  const [error, setError] = useState("");
  return <div className="settings-content settings-hub">
    <header>
      <button className="icon-button" aria-label="返回" onClick={back}><ArrowLeft size={22}/></button>
      <h1 id="dialog-title">设置</h1>
    </header>
    <div className="settings-layout">
      <aside className="settings-side">
      <button className="settings-identity" onClick={snapshot.mailboxId ? edit : connect}>
        <span className="profile-avatar">{avatar ? <img src={avatar} alt="我的头像"/> : initial(snapshot.displayName ?? "我")}</span>
        <span><strong>{snapshot.displayName ?? "本机设备"}</strong><small>{snapshot.mailboxId ? "编辑个人资料" : "连接服务器"}</small></span>
        <ChevronRight size={18}/>
      </button>
      <nav aria-label="设置分类">{tabs.map(([title, Icon], i) =>
        <button key={title} aria-pressed={tab === i} onClick={() => selectTab(i)}>
          <Icon size={19}/>{title}
        </button>)}</nav>
      </aside>
    <div className="settings-main">
    <div hidden={tab !== 0}>
    <h2>隐私状态</h2>
    <section className="trust-summary" aria-label="隐私状态摘要">
      <div className="trust-summary-head"><span className="trust-summary-icon"><ShieldCheck size={18}/></span><span><strong>{preview ? "演示数据已隔离" : snapshot.mailboxId ? "本机身份已创建" : "等待创建本机身份"}</strong><small>{preview ? "不会连接中继，也不会发送消息" : snapshot.mailboxId ? "私钥和聊天记录保留在本机" : "连接服务器后才能开始加密聊天"}</small></span></div>
      <div className="trust-summary-grid">
        <button onClick={() => selectTab(2)}><Server size={16}/><span>连接状态<small>{preview ? "本地预览" : offline ? "中继离线" : snapshot.relayUrl ? "已配置" : "未连接"}</small></span><ChevronRight size={15}/></button>
        <button onClick={() => selectTab(3)}><HardDrive size={16}/><span>数据与备份<small>{preview ? "演示数据" : "查看恢复入口"}</small></span><ChevronRight size={15}/></button>
      </div>
    </section>
    <h2>个性装扮</h2>
    <section className="settings-group">
      <button className="settings-row appearance-entry" onClick={()=>customize("skin")}>
        <Palette size={20}/><span>主界面皮肤<small>布局、颜色、按钮与皮肤包</small></span><ChevronRight size={18}/>
      </button>
      <button className="settings-row" onClick={()=>customize("bubble")}>
        <MessageCircle size={20}/><span>聊天气泡<small>动态效果、气泡颜色与形状</small></span><ChevronRight size={18}/>
      </button>
      <button className="settings-row" onClick={()=>customize("theme")}>
        <Wallpaper size={20}/><span>聊天背景与外观<small>动态主题、深色模式与头像</small></span><ChevronRight size={18}/>
      </button>
    </section>
    <h2>扩展功能</h2>
    <section className="settings-group">
      <button className="settings-row" onClick={plugins}>
        <Puzzle size={20}/><span>插件管理<small>导入模板，管理聊天工具</small></span><ChevronRight size={18}/>
      </button>
      <button className="settings-row" onClick={ai}><Bot size={20}/><span>AI 对话<small>{aiEnabled ? "进入独立对话" : "尚未开启"}</small></span><ChevronRight size={18}/></button>
    </section>
    <h2>快速操作</h2>
    <div className="quick-settings">
      <button onClick={() => selectTab(1)}><Bell size={20}/>消息提醒</button>
      <button onClick={() => selectTab(3)}><HardDrive size={20}/>备份与还原</button>
    </div>
    </div>
    <div hidden={tab !== 1}>
      <h2>通知与后台</h2>
      <section className="settings-group">
        {preview ? <div className="settings-row"><Bell size={20}/><span>系统通知<small>请在电脑或手机客户端中设置</small></span></div> : <NotificationSettings key={snapshot.mailboxId}/>}
      </section>
    </div>
    <div hidden={tab !== 2}>
    <h2>当前连接</h2>
    <section className="settings-group">
      <div className="settings-row"><Server size={20}/>
        <span>{snapshot.mailboxId ? (offline ? "连接中断 · 正在重试" : "已配置") : "尚未连接"}
          <small>{snapshot.relayUrl ?? "首次连接需要填写服务器地址"}</small>
          {snapshot.pending > 0 && <small>{snapshot.pending} 条密文待处理</small>}
        </span>
        {snapshot.mailboxId ? <button className="secondary-button" disabled={refreshing} onClick={refresh}>
          {refreshing ? "检查中…" : "检查连接"}
        </button> : <button className="primary-button" onClick={connect}>连接</button>}
      </div>
      {snapshot.mailboxId && <button className="settings-row" onClick={admin}>
        <ShieldCheck size={20}/><span>服务器管理<small>用管理密码登录，查看和移除成员</small></span><ChevronRight size={18}/>
      </button>}
    </section>
    </div>
    {!preview && <ProfileManager snapshot={snapshot} connect={connect} showProfiles={tab === 2} showBackup={tab === 3}/>}
    <div hidden={tab !== 3}>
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
    <p>聊天 ZIP 仅供阅读。换设备请使用加密备份，卸载应用会丢失未备份的本机数据。</p>
    </div>
    <div hidden={tab !== 4}>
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
    <p>同一服务器的成员可以看到你的昵称、设备地址和在线状态。请妥善保管本机资料和备份密码。</p>
    </div>
    </div>
    </div>
  </div>;
}
