type Trait = { group: string; name: string; spoiler: number };
type Voice = { name: string; original: string | null; note: string | null };
export type Character = {
  id: string;
  name: string;
  original: string | null;
  aliases: string[];
  role: string;
  spoiler: number;
  voices: Voice[];
  traits: Trait[];
  description: string | null;
  age: number | null;
  birthday: [number, number] | null;
  height: number | null;
  weight: number | null;
  blood: string | null;
  sex: string | null;
};
type Tag = { id: string | null; name: string; category: string; rating: number; spoiler: number };
export type Cast = {
  people: Character[];
  hidden: number;
  tags: Tag[];
  hiddenTags: number;
  cached: boolean;
  current: boolean;
};

const roles = new Map([
  ["main", "Главный герой"],
  ["primary", "Главные персонажи"],
  ["side", "Второстепенные персонажи"],
  ["appears", "Эпизодические"],
  ["other", "Прочие персонажи"],
]);
const labels = new Map([
  ["Hair", "Волосы"],
  ["Eyes", "Глаза"],
  ["Body", "Телосложение"],
  ["Clothes", "Одежда"],
  ["Items", "Предметы"],
  ["Personality", "Характер"],
  ["Role", "Роль"],
  ["Engages in", "Занятия"],
  ["Subject of", "Связано с"],
  ["Engages in (Sexual)", "Откровенное (занятия)"],
  ["Subject of (Sexual)", "Откровенное (связано с)"],
]);
const sex = new Map([
  ["f", "Женский"],
  ["m", "Мужской"],
  ["b", "Оба"],
  ["a", "Бесполый"],
]);
export function initials(name: string) {
  const words = name.trim().split(/\s+/);
  return (
    words.length > 1 ? words.slice(0, 2).map((s) => Array.from(s)[0]) : Array.from(name).slice(0, 2)
  )
    .join("")
    .toUpperCase();
}
export function groupCast(people: Character[], query: string) {
  const term = query.trim().toLocaleLowerCase();
  const found = term
    ? people.filter((p) =>
        [p.name, p.original, ...p.aliases, ...p.voices.flatMap((v) => [v.name, v.original])].some((s) =>
          s?.toLocaleLowerCase().includes(term),
        ),
      )
    : people;
  return Array.from(roles, ([key, title]) => ({
    title,
    entries: found.filter((p) => (roles.has(p.role) ? p.role : "other") === key),
  })).filter((g) => g.entries.length);
}
export function groupTags(tags: Tag[]) {
  return [
    ["cont", "Содержание"],
    ["tech", "Технические"],
    ["ero", "Откровенное содержание"],
  ]
    .map(([key, title]) => ({
      title,
      entries: tags.filter((t) => t.category === key).sort((a, b) => b.rating - a.rating),
    }))
    .filter((g) => g.entries.length);
}
export function facts(p: Character, tr = (key: string) => key, language = "ru") {
  const rows: [string, string][] = [];
  if (p.aliases?.length) rows.push(["Другие имена", p.aliases.join(", ")]);
  if (p.sex && sex.has(p.sex)) rows.push(["Пол", tr(sex.get(p.sex)!)]);
  if (p.age != null) rows.push(["Возраст", String(p.age)]);
  if (p.birthday) {
    // Use a leap year in UTC so Feb 29 and the displayed day survive every time zone.
    const [month, day] = p.birthday;
    const date = new Date(Date.UTC(2000, month - 1, day));
    if (date.getUTCMonth() === month - 1 && date.getUTCDate() === day) {
      rows.push(["День рождения", date.toLocaleDateString(language, {
        day: "numeric", month: "long", timeZone: "UTC",
      })]);
    }
  }
  if (p.blood) rows.push(["Группа крови", p.blood.toUpperCase()]);
  if (p.height != null) rows.push(["Рост", p.height + " " + tr("см")]);
  if (p.weight != null) rows.push(["Вес", p.weight + " " + tr("кг")]);
  return rows.map(([label, value]): [string, string] => [tr(label), value]);
}
export function traits(items: Trait[], tr = (key: string) => key) {
  const groups = new Map<string, Set<string>>();
  for (const item of items) {
    const group = item.group || "";
    const names = groups.get(group) ?? new Set<string>();
    names.add(item.name + (item.spoiler ? " ⚠" : ""));
    groups.set(group, names);
  }
  const names = new Set([...labels.keys(), ...Array.from(groups.keys()).sort()]);
  const rows: [string, string][] = [];
  for (const key of names) {
    const values = groups.get(key);
    const label = labels.get(key);
    if (values?.size) rows.push([label ? tr(label) : key || tr("Прочее"), Array.from(values).sort().join(", ")]);
  }
  return rows;
}
