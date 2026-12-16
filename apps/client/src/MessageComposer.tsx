import { useRef } from "react";
import { ImagePlus, Paperclip, Send } from "lucide-react";

type Props = {
  draft: string;
  verified: boolean;
  staging: boolean;
  onChange: (value: string) => void;
  onSend: () => void;
  onAttach: (image: boolean) => void;
};

export function MessageComposer({ draft, verified, staging, onChange, onSend, onAttach }: Props) {
  const input = useRef<HTMLTextAreaElement>(null);

  return <footer className="composer-area">
    <form className="composer" onSubmit={event => {
      event.preventDefault();
      if (!verified || !draft.trim()) return;
      // Focus synchronously while the tap still has user activation.
      input.current?.focus({ preventScroll: true });
      onSend();
    }}>
      <textarea ref={input} aria-label="消息内容" value={draft} disabled={!verified} rows={1}
        placeholder={verified ? "输入消息…" : "请先核验设备"} onChange={event => onChange(event.target.value)}
        onKeyDown={event => {
          if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing &&
              event.keyCode !== 229 && !matchMedia("(pointer: coarse)").matches) {
            event.preventDefault();
            if (draft.trim()) onSend();
          }
        }}/>
      <div className="composer-tools">
        <button type="button" className="icon-button" aria-label="发送文件" title="发送文件"
          disabled={!verified || staging} onClick={() => onAttach(false)}><Paperclip size={19} aria-hidden="true"/></button>
        <button type="button" className="icon-button" aria-label="发送图片" title="发送图片"
          disabled={!verified || staging} onClick={() => onAttach(true)}><ImagePlus size={19} aria-hidden="true"/></button>
      </div>
      {staging ? <span className="composer-progress" role="status">正在处理附件…</span> :
        <span className="composer-shortcuts">Enter 发送 <span>·</span> Shift + Enter 换行</span>}
      <button className="primary-button send-button" aria-label="发送消息" disabled={!verified || !draft.trim()}
        onPointerDown={event => {
          // Prevent the button from taking focus and dismissing an open IME.
          if (event.isPrimary && event.button === 0 && document.activeElement === input.current) {
            event.preventDefault();
          }
        }}>
        <Send size={16} aria-hidden="true"/><span>发送</span>
      </button>
    </form>
  </footer>;
}
