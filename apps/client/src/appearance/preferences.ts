import { useLayoutEffect, useState } from "react";

export const accents = {
  blue: ["海蓝", "#215dc1", "#94bcff"],
  jade: ["青竹", "#087465", "#61d9bf"],
  purple: ["鸢尾", "#7541be", "#c8a7ff"],
  rose: ["玫瑰", "#b22e66", "#ff9ec5"],
  orange: ["暖橙", "#ac490c", "#ffb37a"],
  slate: ["石墨", "#48596f", "#b4c6db"],
} as const;

export const modes = { system: "跟随系统", light: "浅色", dark: "深色" };
export const wallpapers = { dots: "点阵", plain: "纯色", coast: "海岸", dawn: "晨曦" };

export type Appearance = {
  mode: keyof typeof modes;
  accent: keyof typeof accents;
  wallpaper: keyof typeof wallpapers | "photo";
  avatar: string;
  photo: string;
};

const key = "privatechat.appearance.v1";
export const defaults: Appearance = { mode: "system", accent: "blue", wallpaper: "dots", avatar: "", photo: "" };

function validImage(value: unknown) {
  return typeof value === "string" && value.length <= 1_500_000 &&
    /^data:image\/jpeg;base64,[a-zA-Z0-9+/]+={0,2}$/.test(value) ? value : "";
}

function isOption<T extends object>(options: T, value: unknown): value is keyof T {
  return typeof value === "string" && Object.hasOwn(options, value);
}

function load(): Appearance {
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? "{}");
    const photo = validImage(data.photo);
    return {
      mode: isOption(modes, data.mode) ? data.mode : defaults.mode,
      accent: isOption(accents, data.accent) ? data.accent : defaults.accent,
      wallpaper: photo ? "photo" : isOption(wallpapers, data.wallpaper) ? data.wallpaper : defaults.wallpaper,
      avatar: validImage(data.avatar),
      photo,
    };
  } catch {
    return defaults;
  }
}

export function useAppearance() {
  const [saved, setSaved] = useState(load);
  const [draft, setDraft] = useState<Appearance | null>(null);
  const value = draft ?? saved;
  const { mode, accent, wallpaper, photo } = value;

  useLayoutEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = mode === "dark" || (mode === "system" && media.matches);
      document.documentElement.dataset.theme = dark ? "dark" : "light";
      document.querySelector('meta[name="theme-color"]')?.setAttribute("content", dark ? "#111823" : "#f3f6fc");
    };
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [mode]);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.style.setProperty("--brand-light", accents[accent][1]);
    root.style.setProperty("--brand-dark", accents[accent][2]);
  }, [accent]);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.wallpaper = wallpaper;
    if (photo) root.style.setProperty("--photo", 'url("' + photo + '")');
    else root.style.removeProperty("--photo");
  }, [wallpaper, photo]);

  function save() {
    localStorage.setItem(key, JSON.stringify(value));
    setSaved(value);
    setDraft(null);
  }

  return {
    value, save,
    saveAvatar: (avatar: string) => {
      const next = { ...saved, avatar };
      localStorage.setItem(key, JSON.stringify(next));
      setSaved(next);
    },
    discard: () => setDraft(null),
    update: (patch: Partial<Appearance>) => setDraft(current => ({ ...(current ?? saved), ...patch })),
  };
}

// Encode a fresh, size-limited image locally. Never persist the source file or its metadata.
export async function prepareImage(file: File, avatar: boolean) {
  if (!["image/jpeg", "image/png", "image/webp"].includes(file.type)) {
    throw new Error("请选择 JPG、PNG 或 WebP 图片。");
  }
  if (file.size > 16 * 1024 * 1024) throw new Error("请选择不超过 16 MB 的图片。");
  const image = await createImageBitmap(file);
  try {
    const side = Math.min(image.width, image.height);
    const width = avatar ? side : image.width;
    const height = avatar ? side : image.height;
    const scale = Math.min(1, (avatar ? 320 : 1600) / Math.max(width, height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("无法处理图片，请换一张重试。");
    context.fillStyle = "#fff";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(image, (image.width - width) / 2, (image.height - height) / 2,
      width, height, 0, 0, canvas.width, canvas.height);
    for (const quality of [0.86, 0.7, 0.5]) {
      const url = validImage(canvas.toDataURL("image/jpeg", quality));
      if (url) return url;
    }
    throw new Error("图片压缩后仍然过大，请换一张重试。");
  } finally {
    image.close();
  }
}
