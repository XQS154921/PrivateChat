import { empty, type Contact, type Message, type Snapshot } from "./api";

const now = Math.floor(Date.now() / 1000);
const file: NonNullable<Message["file"]> = {
  id: "demo-file", image: false, size: 2467000, progress: 0, active: false, recipients: 1, state: "offered",
};

function thread(messages: ReadonlyArray<[number, boolean, string, Message["file"]?]>): Message[] {
  return messages.map(([minutes, mine, body, attachment], i) => ({
    seq: i + 1, at: now - minutes * 60, body, mine, state: "demo", file: attachment ?? null,
  }));
}

export const demoThreads: Record<string, Message[]> = {
  lin: thread([
    [48, false, "周六要不要去走西山那条线？听说这两天能看到云海。"],
    [46, true, "好呀！我把相机带上。我们几点出发？"],
    [45, false, "八点，地铁口见。路线我也整理了一份，你可以离线看。"],
    [44, false, "周末徒步路线.pdf", file],
    [41, true, "收到。我来带热咖啡，你选路线。"],
    [38, false, "成交！走到山顶再拍一张合照。"],
  ]),
  zhou: thread([[66, false, "照片整理好啦，回头发给你。"]]),
  xu: thread([[104, false, "下周的展览你有空一起去吗？"]]),
  chen: thread([[1420, false, "把歌单留在这里，下次继续听。"]]),
  meng: thread([[1620, true, "没问题，到时候见。"]]),
  xia: thread([[2840, false, "设备已经核验好了。"]]),
};

const people: Array<[string, string]> = [
  ["lin", "小林"], ["zhou", "周屿"], ["xu", "许知夏"],
  ["chen", "阿澈"], ["meng", "孟遥"], ["xia", "夏木"],
];
const contacts: Contact[] = people.map(([mailboxId, displayName]) => {
  const last = demoThreads[mailboxId].at(-1)!;
  return { mailboxId, displayName, verified: true, code: "", last: last.body, time: last.at, unread: 0 };
});

export const demoSnapshot: Snapshot = { ...empty, displayName: "林舟", contacts };
