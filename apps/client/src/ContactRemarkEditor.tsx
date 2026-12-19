import { useEffect, useRef, useState, type FormEvent } from "react";
import { Check, Trash2, X } from "lucide-react";
import { REMARK_MAX_LENGTH } from "./contactRemarks";

type Props = {
  originalName: string;
  remark: string;
  onSave: (remark: string) => void;
  onClear: () => void;
  onCancel: () => void;
};

export function ContactRemarkEditor({ originalName, remark, onSave, onClear, onCancel }: Props) {
  const [value, setValue] = useState(remark);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const node = input.current;
    if (!node) return;
    node.focus();
    node.select();
  }, []);

  const trimmed = value.trim();
  const canSave = !!trimmed && trimmed !== remark;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (canSave) onSave(trimmed);
  }

  return <form id="contact-remark-editor" className="remark-editor" onSubmit={submit}
    aria-label={`编辑「${originalName}」的本机备注`}>
    <div className="remark-editor-row">
      <label htmlFor="contact-remark-input">联系人备注</label>
      <input ref={input} id="contact-remark-input" className="remark-input" type="text"
        value={value} maxLength={REMARK_MAX_LENGTH} autoComplete="off" enterKeyHint="done"
        placeholder={`给「${originalName}」起个本机备注`}
        onChange={event => setValue(event.target.value)}
        onKeyDown={event => {
          if (event.key === "Escape") {
            event.preventDefault();
            onCancel();
          }
        }}/>
      <div className="remark-editor-actions">
        <button type="submit" className="primary-button remark-save" disabled={!canSave}>
          <Check size={15} aria-hidden="true"/>保存
        </button>
        {remark && <button type="button" className="secondary-button remark-clear" onClick={onClear}>
          <Trash2 size={15} aria-hidden="true"/>清除备注
        </button>}
        <button type="button" className="secondary-button" onClick={onCancel}>
          <X size={15} aria-hidden="true"/>取消
        </button>
      </div>
    </div>
    <p className="remark-hint">备注仅保存在本机，不会同步给对方。原名：{originalName}（{value.length}/{REMARK_MAX_LENGTH}）</p>
  </form>;
}
