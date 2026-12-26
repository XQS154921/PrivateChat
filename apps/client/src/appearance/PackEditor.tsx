import { useRef, useState } from "react";
import { Check, FileUp, Download, Send, Trash2, ImagePlus } from "lucide-react";
import { call, friendly, preview, type Contact } from "../api";
import { applyPack, areas, bubbles, parsePack, readPack, skins, type Pack, type Region } from "./skins";
import { prepareImage, type useAppearance } from "./preferences";

export function PackEditor({kind,preferences,contacts,onSent}:{
  kind:Pack["kind"]; preferences:ReturnType<typeof useAppearance>; contacts:Contact[]; onSent:(id:string)=>void
}){
  const {value,update}=preferences;
  const built=kind==="skin"?skins:bubbles;
  const options=[...built,...value.packs.filter(p=>p.kind===kind)];
  const current=options.find(p=>p.name===value[kind]);
  const [name,setName]=useState("");
  const [status,setStatus]=useState("");
  const [peer,setPeer]=useState("");
  const [busy,setBusy]=useState(false);
  const [region,setRegion]=useState<Region>("primary");
  const input=useRef<HTMLInputElement>(null);
  const image=useRef<HTMLInputElement>(null);

  function set(item:Pack){
    try {update(applyPack(parsePack(item), value.packs));setStatus("");}
    catch(e){setStatus(friendly(e));}
  }
  function patch(change:Partial<Pack>){
    if(current)set({...current,...change} as Pack);
  }
  async function importPack(file:File){
    try{
      if(file.size>1600000)throw new Error("包体不能超过 1.6 MB");
      const item=readPack(await file.text());
      if(item.kind!==kind)throw new Error("请从对应的皮肤或气泡分类导入");
      setName("");set(item);
    }catch(e){setStatus(e instanceof SyntaxError?"文件格式错误":friendly(e));}
  }
  async function submit(send:boolean){
    if(!current||busy)return;
    setBusy(true);
    try{
      const item=parsePack({...current,name:name.trim()||current.name});
      const data=JSON.stringify(item,null,2);
      const filename=item.name+(kind==="skin"?".pcskin":".pcbubble");
      if(send){
        const id=await call<string>("share_pack",{peer,filename,data});
        onSent(id);setStatus("已加入发送队列");
      } else if(preview){
        const a=document.createElement("a");
        a.download=filename;
        a.href=URL.createObjectURL(new Blob([data],{type:"application/json"}));
        a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);
      } else if(await call<boolean>("export_pack",{filename,data}))setStatus("外观包已保存");
    }catch(e){setStatus(friendly(e));}finally{setBusy(false);}
  }
  function color(label:string, hex:string,onChange:(s:string)=>void){
    return <label className="pack-color">{label}<input type="color" value={hex} onChange={e=>onChange(e.target.value)}/></label>;
  }
  function slider(label:string,key:"radius"|"size"|"button"|"spacing"|"text"|"seconds",v:number,min:number,max:number){
    return <label className="pack-slider">{label}<input type="range" min={min} max={max} value={v} onChange={e=>patch({[key]:Number(e.target.value)})}/><output>{v}</output></label>;
  }
  return <div className="pack-editor">
    <input hidden ref={input} type="file" onChange={e=>{const f=e.target.files?.[0];e.target.value="";if(f)void importPack(f);}}/>
    <input hidden ref={image} type="file" accept="image/jpeg,image/png,image/webp" onChange={async e=>{
      const file=e.target.files?.[0];e.target.value="";
      if(!file)return;
      try{setBusy(true);patch({photo:await prepareImage(file,false)});}catch(e){setStatus(friendly(e));}finally{setBusy(false);}
    }}/>
    <div className="pack-choices">
      {kind==="bubble" && <button aria-pressed={!current} onClick={()=>update({bubble:""})}><i/>跟随主题</button>}
      {options.map(p=><button key={p.name} aria-pressed={p===current} onClick={()=>{update({[kind]:p.name});setName("");setStatus("");}}>
        <i style={{background:p.kind==="skin"?(p.photo?'url("'+p.photo+'") center/cover':"linear-gradient(125deg,"+p.tint+","+p.end+")"):"linear-gradient(125deg,"+p.from+","+p.to+")"}}>{p===current&&<Check size={17}/>}</i>{p.name}
      </button>)}
    </div>
    {current?.kind === "skin" && current.pattern === "stars" && !current.photo &&
      <small className="art-credit">「白龙娘·圣诞来信」插画作者 · ZipZipPipe</small>}
    <div className="pack-actions">
      <button className="secondary-button" disabled={busy} onClick={()=>input.current?.click()}><FileUp size={16}/>导入</button>
      {current?.kind==="skin" && <button className="secondary-button" disabled={busy} onClick={()=>image.current?.click()}><ImagePlus size={16}/>背景图</button>}
      {current?.kind==="skin" && current.photo && <button className="appearance-link" onClick={()=>patch({photo:undefined})}>移除图片</button>}
      {current && value.packs.includes(current) && <button className="appearance-link" onClick={()=>update({packs:value.packs.filter(p=>p!==current),[kind]:built[0].name})}><Trash2 size={15}/>移除</button>}
    </div>
    {current && <>
      <details className="pack-edit"><summary>自定义{kind==="skin"?"界面与按钮":"气泡样式"}</summary>
      {current.kind==="skin"?<>
        <div className="pack-actions">
          {color("主色",current.tint,tint=>patch({tint}))}
          {color("辅色",current.end,end=>patch({end}))}
          <select aria-label="装饰" value={current.pattern} onChange={e=>patch({pattern:e.target.value as "stars"|"wave"|"plain"})}>
            <option value="stars">圣诞飘雪</option><option value="wave">海湾帆船</option><option value="plain">简洁</option>
          </select>
        </div>
        <div className="pack-actions">
          <select aria-label="界面区域" value={region} onChange={e=>setRegion(e.target.value as Region)}>
            {Object.entries(areas).map(([key,label])=><option value={key} key={key}>{label}</option>)}
          </select>
          {color("颜色",current.colors[region]||current.tint,c=>patch({colors:{...current.colors,[region]:c}}))}
          <button className="appearance-link" onClick={()=>{const colors={...current.colors};delete colors[region];patch({colors});}}>重置</button>
        </div>
        {slider("按钮圆角","button",current.button,4,30)}
        {slider("按钮高度","size",current.size,40,52)}
        {slider("会话高度","spacing",current.spacing,68,92)}
        {slider("字号 %","text",current.text,90,115)}
      </>:<>
        <div className="pack-actions">
          {color("渐变起点",current.from,from=>patch({from}))}
          {color("渐变终点",current.to,to=>patch({to}))}
          {color("我的文字",current.ink,ink=>patch({ink}))}
          {color("对方气泡",current.incoming,incoming=>patch({incoming}))}
          {color("对方文字",current.incomingInk,incomingInk=>patch({incomingInk}))}
          <select aria-label="气泡动效" value={current.effect} onChange={e=>patch({effect:e.target.value as "glow"|"sparkle"|"still"})}>
            <option value="glow">流光</option><option value="sparkle">星屑</option><option value="still">静态</option>
          </select>
        </div>
        {slider("动画秒数","seconds",current.seconds,3,60)}
      </>}
      {slider("圆角","radius",current.radius,4,30)}
      </details>
      <details className="pack-edit"><summary>导出与分享</summary>
        <input maxLength={24} value={name} onChange={e=>setName(e.target.value)} placeholder={current.name} aria-label="分享名称"/>
        {current.kind==="skin" && current.photo && <p>分享包会包含你选择的主界面背景图片。</p>}
        <div className="pack-actions">
          <button disabled={busy} className="secondary-button" onClick={()=>void submit(false)}><Download size={15}/>导出文件</button>
          {!preview && contacts.length>0 && <>
            <select aria-label="分享给联系人" value={peer} onChange={e=>setPeer(e.target.value)}>
              <option value="">选择联系人</option>
              {contacts.map(c=><option key={c.mailboxId} value={c.mailboxId}>{c.displayName} · {c.mailboxId.slice(0,6)}</option>)}
            </select>
            <button className="primary-button" disabled={busy||!peer} onClick={()=>void submit(true)}><Send size={15}/>发送</button>
          </>}
        </div>
      </details>
    </>}
    {status && <p role="status">{status}</p>}
  </div>;
}
