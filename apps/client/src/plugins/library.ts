import { builtins, type ChatPlugin, type TemplateAction } from "./registry";

type TextPlugin = Omit<ChatPlugin, "actions"> & {
  apiVersion: 1;
  actions: TemplateAction[];
};

export type Library = { installed: TextPlugin[]; disabled: string[] };
const storageKey = "private-chat.plugins.v1";
export const maxPluginBytes = 64 * 1024;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function validText(value: unknown, maxLength: number): value is string {
  return typeof value === "string" && !!value.trim() && value.length <= maxLength;
}

function parsePlugin(data: unknown): TextPlugin {
  if (!isRecord(data) || data.apiVersion !== 1) throw new Error("仅支持 apiVersion 为 1 的插件。");
  const { id, name, version, description, actions } = data;
  if (typeof id !== "string" || !/^[a-z][a-z0-9.-]{0,63}$/.test(id)) {
    throw new Error("插件 ID 应以小写字母开头，仅包含小写字母、数字、点或短横线，最多 64 位。");
  }
  if (!validText(name, 40) || !validText(version, 24) || !validText(description, 160)) {
    throw new Error("请检查插件名称、版本和描述。");
  }
  if (!Array.isArray(actions) || actions.length < 1 || actions.length > 30) {
    throw new Error("每个插件需要包含 1 至 30 个操作。");
  }
  const labels = new Set<string>();
  const commands = actions.map((item): TemplateAction => {
    if (!isRecord(item) || !validText(item.label, 40)) throw new Error("请填写操作名称，最多 40 个字符。");
    const label = item.label.trim();
    if (labels.has(label)) throw new Error("同一插件中的按钮名称不能重复。");
    labels.add(label);
    if (validText(item.insert, 4096) && !("template" in item)) {
      return { label, insert: item.insert.replace(/\r\n?/g, "\n") };
    }
    if (!validText(item.template, 4096) || "insert" in item) {
      throw new Error("每个操作请填写 insert 或 template 其中一项，最多 4096 个字符。");
    }
    const template = item.template.replace(/\r\n?/g, "\n");
    const literal = template.replace(/\{\{(date|time|text)\}\}/g, "");
    if (literal.includes("{{") || literal.includes("}}") || template.split("{{text}}").length > 2) {
      throw new Error("模板支持 {{date}}、{{time}} 和 {{text}}，其中 {{text}} 最多使用一次。");
    }
    return { label, template };
  });
  return { apiVersion: 1, id, name: name.trim(), description: description.trim(), version: version.trim(), actions: commands };
}

function checkId(plugin: ChatPlugin, installed: ChatPlugin[]) {
  if ([...builtins, ...installed].some(other => other.id === plugin.id)) {
    throw new Error(`插件 ID「${plugin.id}」已被使用。`);
  }
}

export function importPlugin(source: string, installed: ChatPlugin[]) {
  if (new TextEncoder().encode(source).length > maxPluginBytes) throw new Error("插件文件不能超过 64 KiB。");
  let data: unknown;
  try {
    data = JSON.parse(source.trim());
  } catch {
    throw new Error("JSON 格式有误，请检查后再试。");
  }
  const plugin = parsePlugin(data);
  checkId(plugin, installed);
  return plugin;
}

export function loadLibrary(): { library: Library; error?: string } {
  const library: Library = { installed: [], disabled: [] };
  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return { library };
    const saved: unknown = JSON.parse(raw);
    if (!isRecord(saved) || !Array.isArray(saved.installed) || !Array.isArray(saved.disabled)) {
      throw new Error();
    }
    library.disabled = saved.disabled.filter(value => typeof value === "string");
    for (const data of saved.installed) {
      try {
        const plugin = parsePlugin(data);
        checkId(plugin, library.installed);
        library.installed.push(plugin);
      } catch {
        // Keep working plugins available if an individual entry is incompatible.
      }
    }
    if (library.installed.length !== saved.installed.length) {
      return { library, error: "已跳过无法读取的插件，请重新导入。" };
    }
    return { library };
  } catch {
    return { library, error: "无法读取本机插件设置，已加载内置插件。" };
  }
}

export function saveLibrary(library: Library) {
  try {
    localStorage.setItem(storageKey, JSON.stringify(library));
  } catch {
    throw new Error("无法保存插件设置，请检查本机可用空间。");
  }
}
