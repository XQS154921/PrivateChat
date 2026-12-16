export function initial(name: string) {
  return Array.from(name.trim())[0]?.toUpperCase() ?? "?";
}

export function avatarTone(id: string) {
  let hash = 0;
  for (const character of id) hash = (hash * 31 + character.codePointAt(0)!) >>> 0;
  return `avatar-${hash % 6}`;
}
