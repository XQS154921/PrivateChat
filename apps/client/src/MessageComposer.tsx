import { useRef, type RefObject } from "react";
import { Smile, ImagePlus, Paperclip, Puzzle, Send } from "lucide-react";

type Props = {
  ref: RefObject<HTMLTextAreaElement | null>;
  group?: boolean;
  onTools: () => void;
  draft: string;
  onChange: (value: string) => void;
  onSend: () => void;
  onAttach: (image: boolean) => void;
};

export function MessageComposer({ ref: input, draft, group, onChange, onSend, onAttach, onTools }: Props) {
  const panel = useRef<HTMLDivElement>(null);
  function insertEmoji(emoji: string) {
    const node = input.current;
    if (!node) return;
    const start = node.selectionStart;
    onChange(draft.slice(0, start) + emoji + draft.slice(node.selectionEnd));
    panel.current?.hidePopover();
    node.focus({ preventScroll: true });
    requestAnimationFrame(() => node.setSelectionRange(start + emoji.length, start + emoji.length));
  }
  return <footer className="composer-area">
    <form className="composer" onSubmit={event => {
      event.preventDefault();
      if (!draft.trim()) return;
      // Focus synchronously while the tap still has user activation.
      input.current?.focus({ preventScroll: true });
      onSend();
    }}>
      <textarea ref={input} aria-label="消息内容" value={draft} rows={1}
        placeholder="输入消息…" title="Enter 发送，Shift + Enter 换行" onChange={event => onChange(event.target.value)}
        onKeyDown={event => {
          if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing &&
              event.keyCode !== 229 && !matchMedia("(pointer: coarse)").matches) {
            event.preventDefault();
            if (draft.trim()) onSend();
          }
        }}/>
      <div className="composer-tools">
        <button type="button" className="icon-button" title="表情" aria-label="表情" popoverTarget="emoji-panel"
          onClick={e => {
            const rect = e.currentTarget.closest("form")!.getBoundingClientRect();
            if (panel.current) {
              panel.current.style.left = Math.max(8, Math.min(rect.left, innerWidth - 304)) + "px";
              panel.current.style.bottom = innerHeight - rect.top + 6 + "px";
            }
          }}><Smile size={20}/></button>
        <div ref={panel} id="emoji-panel" popover="auto" aria-label="常用表情">
          {"😀 😂 🥰 😎 🤔 😭 🥹 😅 🤣 😍 🤗 😴 😳 🙃 🫡 🤩 👋 👍 👏 🙏 💪 🤝 👌 ✌️ ❤️ 🎉 🔥 ✨ 🌙 🌹 ☕ 🐉".split(" ").map(emoji =>
            <button type="button" key={emoji} onClick={() => insertEmoji(emoji)}>{emoji}</button>)}
        </div>
        {!group && <><button type="button" className="icon-button" aria-label="发送文件" title="发送文件"
          onClick={() => onAttach(false)}><Paperclip size={19} aria-hidden="true"/></button>
        <button type="button" className="icon-button" aria-label="发送图片" title="发送图片"
          onClick={() => onAttach(true)}><ImagePlus size={19} aria-hidden="true"/></button></>}
        <button type="button" className="icon-button" aria-label="聊天工具" title="聊天工具"
          onClick={onTools}><Puzzle size={19} aria-hidden="true"/></button>
      </div>

      <button className="primary-button send-button" aria-label="发送消息" disabled={!draft.trim()}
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
