export type TemplateAction =
  | { label: string; insert: string }
  | { label: string; template: string };

export type DraftAction =
  | TemplateAction
  | { label: string; transform: (text: string) => string };

export type ChatPlugin = {
  id: string;
  name: string;
  version: string;
  description: string;
  actions: DraftAction[];
};

const quickReplies: ChatPlugin = {
  id: "quick-replies",
  name: "快捷回复",
  version: "1.0",
  description: "将常用回复插入光标位置。",
  actions: [
    { label: "收到", insert: "收到，谢谢！" },
    { label: "稍后回复", insert: "我现在有点忙，稍后回复你。" },
    { label: "路上", insert: "我已经在路上了。" },
  ],
};

const tidyText: ChatPlugin = {
  id: "tidy-text",
  name: "文本整理",
  version: "1.0",
  description: "整理选中文字，未选择时处理整篇草稿。",
  actions: [
    { label: "去掉多余空行", transform: text => text.replace(/\n([ \t]*\n){2,}/g, "\n\n") },
    {
      label: "转为清单",
      transform: text => text.split("\n").map(line => line.trim() ? "• " + line.trim() : line).join("\n"),
    },
  ],
};

// Only bundled code can register a transform function.
export const builtins: ChatPlugin[] = [quickReplies, tidyText];

function expandTemplate(template: string, input: string) {
  const now = new Date();
  const twoDigits = (value: number) => String(value).padStart(2, "0");
  const date = [now.getFullYear(), twoDigits(now.getMonth() + 1), twoDigits(now.getDate())].join("-");
  const time = twoDigits(now.getHours()) + ":" + twoDigits(now.getMinutes());
  return template.replace(/\{\{(date|time|text)\}\}/g, (_, name) => {
    if (name === "date") return date;
    if (name === "time") return time;
    return input;
  });
}

export function editDraft(action: DraftAction, draft: string, start: number, end: number) {
  const needsText = "transform" in action || ("template" in action && action.template.includes("{{text}}"));
  if (needsText && start === end) {
    start = 0;
    end = draft.length;
  }
  const input = draft.slice(start, end);
  if (needsText && !input.trim()) throw new Error("请先输入要处理的文字。");

  let replacement: string;
  if ("insert" in action) replacement = action.insert;
  else if ("template" in action) replacement = expandTemplate(action.template, input);
  else replacement = action.transform(input);
  if (typeof replacement !== "string") throw new Error("插件返回的内容无效。");
  const text = draft.slice(0, start) + replacement + draft.slice(end);
  if (new TextEncoder().encode(text).length > 32 * 1024) {
    throw new Error("处理后的消息超过 32 KiB，请先缩短草稿。");
  }
  return { text, caret: start + replacement.length };
}
