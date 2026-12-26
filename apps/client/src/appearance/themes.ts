export const effects = ["aurora", "stars", "petals", "tide"] as const;
export type Theme = {
  version: 1;
  name: string;
  effect: typeof effects[number];
  colors: [string, string, string];
  seconds: number;
};

export const presets: Theme[] = [
  { version: 1, name: "极光漫游", effect: "aurora", colors: ["#6049df","#16dccb","#ef74ff"], seconds: 14 },
  { version: 1, name: "星河列车", effect: "stars", colors: ["#5051dc","#4caaff","#bf77fa"], seconds: 24 },
  { version: 1, name: "樱花雨", effect: "petals", colors: ["#db3874","#ffa681","#d389fa"], seconds: 18 },
  { version: 1, name: "蓝色潮汐", effect: "tide", colors: ["#0675ce","#21d2e4","#15c393"], seconds: 12 },
];

export function validTheme(x: unknown): x is Theme {
  if (!x || typeof x !== "object") return false;
  const t = x as Partial<Theme>;
  return Object.keys(t).every(k => Object.hasOwn(presets[0], k)) &&
    t.version === 1 && typeof t.name === "string" && t.name.trim() === t.name &&
    t.name.length > 0 && t.name.length <= 24 && !/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/.test(t.name) &&
    !!t.effect && effects.includes(t.effect) && Array.isArray(t.colors) && t.colors.length === 3 &&
    t.colors.every(c => typeof c === "string" && /^#[0-9a-f]{6}$/i.test(c)) &&
    typeof t.seconds === "number" && Number.isInteger(t.seconds) && t.seconds >= 6 && t.seconds <= 90;
}

export function library(input: unknown): Theme[] {
  const names = new Set(presets.map(p => p.name));
  return Array.isArray(input) ? input.filter(t => {
    if (!validTheme(t) || names.has(t.name)) return false;
    names.add(t.name);
    return true;
  }).slice(0, 24) : [];
}

// Preserve hue while giving white text sufficient contrast on either gradient stop.
export function inkColor(hex: string) {
  const channels = [1,3,5].map(i => parseInt(hex.slice(i,i+2),16));
  const linear = (x: number) => x <= 10 ? x / 3294.6 : ((x / 255 + .055) / 1.055) ** 2.4;
  while (channels.reduce((sum, c, i) => sum + linear(c) * [.2126,.7152,.0722][i], 0) > .18) {
    channels.forEach((c,i) => channels[i] = Math.floor(c * .95));
  }
  return "rgb(" + channels.join(",") + ")";
}
