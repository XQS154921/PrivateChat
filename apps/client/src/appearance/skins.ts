export const areas = {
  canvas:"页面底色", surface:"面板", ink:"正文", muted:"辅助文字", line:"分隔线", accent:"主题色",
  sidebar:"会话列表", header:"顶部栏", nav:"导航栏", search:"搜索框", selected:"选中背景", badge:"未读角标",
  icons:"工具图标", primary:"主按钮", primaryText:"按钮文字", secondary:"次按钮", secondaryText:"次按钮文字",
  send:"发送按钮", composer:"输入栏", field:"输入框", settings:"设置页", dialog:"弹窗", link:"链接", danger:"警告"
};
export type Region = keyof typeof areas;
export type Skin = { kind:"skin"; version:1; name:string; pattern:"stars"|"wave"|"plain"; tint:string; end:string;
  radius:number; button:number; size:number; spacing:number; text:number; colors:Partial<Record<Region,string>>; photo?:string };
export type Bubble = { kind:"bubble"; version:1; name:string; effect:"glow"|"sparkle"|"still"; from:string; to:string; ink:string; incoming:string; incomingInk:string; radius:number; seconds:number };
export type Pack = Skin | Bubble;
export const skins:Skin[]=[
  {kind:"skin",version:1,name:"白龙娘·圣诞来信",pattern:"stars",tint:"#ba385f",end:"#e9a257",radius:20,button:16,size:42,spacing:74,text:100,colors:{}},
  {kind:"skin",version:1,name:"薄荷海湾",pattern:"wave",tint:"#0ca197",end:"#48b9df",radius:14,button:12,size:44,spacing:80,text:100,colors:{}}
];
export const bubbles:Bubble[]=[
  {kind:"bubble",version:1,name:"极光流彩",effect:"glow",from:"#345ad1",to:"#8635be",ink:"#ffffff",incoming:"#e7eeff",incomingInk:"#18274c",radius:19,seconds:7},
  {kind:"bubble",version:1,name:"星屑浮光",effect:"sparkle",from:"#124f73",to:"#117575",ink:"#ffffff",incoming:"#def8f4",incomingInk:"#12383c",radius:15,seconds:12}
];
const hex=(x:unknown)=>typeof x==="string" && /^#[\da-f]{6}$/i.test(x);
const range=(n:number,min:number,max:number)=>Number.isInteger(n)&&n>=min&&n<=max;
export function parsePack(input:unknown):Pack {
  const x=input as Pack;
  const error=new Error("无法导入，请检查皮肤包版本、颜色和参数范围");
  if(!x || !["skin","bubble"].includes(x.kind) || x.version!==1 || typeof x.name!=="string" ||
    !x.name.trim() || x.name.length>24 || /[\u0000-\u001f\u202a-\u202e\u2066-\u2069<>:"/\\|?*]/.test(x.name) ||
    !range(x.radius,4,30)) throw error;
  const template=x.kind==="skin"?{...skins[0],photo:""}:bubbles[0];
  if(Object.keys(x).some(k=>!Object.hasOwn(template,k)))throw error;
  if(x.kind==="skin"){
    if(!["stars","wave","plain"].includes(x.pattern)||!hex(x.tint)||!hex(x.end)||!range(x.button,4,30)||
      !range(x.size,40,52)||!range(x.spacing,68,92)||!range(x.text,90,115)||!x.colors||typeof x.colors!=="object"||Array.isArray(x.colors)||
      Object.entries(x.colors).some(([k,v])=>!Object.hasOwn(areas,k)||!hex(v))||
      (x.photo!==undefined && (typeof x.photo!=="string"||x.photo.length>1500000||!/^data:image\/jpeg;base64,\/9j\/[A-Za-z0-9+/]+=*$/.test(x.photo))))throw error;
  }else if(!["glow","sparkle","still"].includes(x.effect)||![x.from,x.to,x.ink,x.incoming,x.incomingInk].every(hex)||!range(x.seconds,3,60))throw error;
  return x;
}
export function readPack(text:string){
  if(new Blob([text]).size>1600000)throw new Error("外观包超过 1.6 MB");
  return parsePack(JSON.parse(text));
}
export function restorePacks(raw:unknown):Pack[]{
  const result:Pack[]=[];
  if(Array.isArray(raw)) for(const item of raw.slice(0,24)){
    try { result.push(parsePack(item)); } catch { /* Ignore only this malformed entry. */ }
  }
  return result;
}
export function applyPack(item:Pack, saved:Pack[]){
  const list=item.kind==="skin"?skins:bubbles;
  const match=list.find(p=>p.name===item.name);
  if(match && JSON.stringify(item)===JSON.stringify(match))return {[item.kind]:item.name};
  const name=match ? item.name+" · 自制":item.name;
  const installed=[{...item,name},...saved.filter(p=>p.kind!==item.kind||p.name!==name)];
  if(installed.length>24)throw new Error("最多安装 24 个外观包，请先移除一个");
  return {packs:installed,[item.kind]:name};
}
