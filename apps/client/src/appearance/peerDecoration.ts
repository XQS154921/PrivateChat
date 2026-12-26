import type { CSSProperties } from "react";
const color=(x:unknown)=>typeof x==="string"&&/^#[a-f0-9]{6}$/i.test(x);
export function peerDecoration(look?:string|null) {
  if (!look || look.length > 2048) return {};
  try {
    const { palette, bubble, pattern } = JSON.parse(look);
    const style:Record<string,string>={};
    let effect:string|undefined;
    if(Array.isArray(palette)&&palette.length===2&&palette.every(color)){
      style["--peer-a"]=palette[0];
      style["--peer-b"]=palette[1];
    }
    if(Array.isArray(bubble)&&bubble.length===6&&bubble.slice(0,3).every(color)){
      const [from,to,ink,radius,motion,seconds]=bubble;
      if(Number.isInteger(radius)&&radius>=4&&radius<=30&&Number.isInteger(seconds)&&seconds>=3&&seconds<=60&&["glow","sparkle","still"].includes(motion)){
        effect=motion;
        Object.assign(style,{"--peer-from":from,"--peer-to":to,"--peer-ink":ink,"--peer-radius":radius+"px","--peer-speed":seconds+"s"});
      }
    }
    return {"data-peer-art":pattern==="stars"||pattern==="wave"?pattern:undefined,"data-peer-bubble":effect,"data-peer-skin":style["--peer-a"]?"yes":undefined,style:style as CSSProperties};
  } catch { return {}; }
}
