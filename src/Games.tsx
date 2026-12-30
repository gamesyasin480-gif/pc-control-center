import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Profile = { name: string; exe: string; brightness: number; contrast: number; gamma: number; red: number; green: number; blue: number };
type State = { profiles: Profile[]; active: string | null; status: string };

const natural: Profile = { name: "", exe: "", brightness: 0, contrast: 1, gamma: 1, red: 1, green: 1, blue: 1 };
const presets: Record<string, Partial<Profile>> = {
  Natural: {}, Vibrant: { contrast: 1.12 }, Cinematic: { contrast: 1.08, brightness: -0.03 },
  Competitive: { gamma: 1.25, brightness: 0.03 }, Warm: { blue: 0.88, green: 0.96 }, Cool: { red: 0.9 },
};
const sliders: [keyof Profile, string, string, number, number][] = [
  ["brightness", "السطوع", "Brightness", -0.1, 0.1], ["contrast", "التباين", "Contrast", 0.8, 1.2], ["gamma", "جاما", "Gamma", 0.8, 1.4],
  ["red", "أحمر", "Red", 0.8, 1], ["green", "أخضر", "Green", 0.8, 1], ["blue", "أزرق", "Blue", 0.8, 1],
];

export function Games({ lang }: { lang: number }) {
  const t = (ar: string, en: string) => (lang === 0 ? ar : en);
  const [state, setState] = useState<State>({ profiles: [], active: null, status: "" });
  const [form, setForm] = useState<Profile>(natural);
  const [apps, setApps] = useState<string[]>([]);
  const load = () => invoke<State>("colors").then(setState);

  useEffect(() => {
    load();
    invoke<{ groups: { name: string; safe: boolean }[] }>("snapshot").then(s => setApps(s.groups.filter(g => g.safe).map(g => g.name)));
    const timer = setInterval(load, 2000);
    return () => clearInterval(timer);
  }, []);

  const ready = form.name.trim() !== "" && form.exe.trim() !== "";
  const save = () => invoke("color_save", { profile: form }).then(load);

  return (
    <section>
      <p>{t("تتغير ألوان الشاشة الرئيسية كلها ما دامت اللعبة مفتوحة، ثم تعود. قد لا تعمل مع HDR.",
        "Colors change for the whole main display while the game runs, then revert. May not work with HDR.")}</p>
      <div className="row">
        <input placeholder={t("اسم البروفايل", "Profile name")} value={form.name} onChange={e => setForm({ ...form, name: e.target.value })} />
        <input list="apps" dir="ltr" placeholder="game.exe" value={form.exe} onChange={e => setForm({ ...form, exe: e.target.value })} />
        <datalist id="apps">{apps.map(a => <option key={a} value={a} />)}</datalist>
      </div>
      <div className="row">{Object.entries(presets).map(([name, values]) => (
        <button key={name} className="ghost" onClick={() => setForm({ ...natural, name: form.name, exe: form.exe, ...values })}>{name}</button>))}</div>
      {sliders.map(([key, ar, en, min, max]) => (
        <label key={key} className="row">
          <span style={{ width: 80 }}>{t(ar, en)}</span>
          <input type="range" min={min} max={max} step={0.01} value={form[key] as number} onChange={e => setForm({ ...form, [key]: +e.target.value })} />
          <bdi>{(form[key] as number).toFixed(2)}</bdi>
        </label>))}
      <div className="row">
        <button disabled={!ready} onClick={save}>{t("حفظ", "Save")}</button>
        <button disabled={!ready} onClick={() => save().then(() => invoke("color_apply", { name: form.name })).then(load)}>{t("حفظ وتجربة الآن", "Save and apply now")}</button>
        <button className="ghost" onClick={() => invoke("color_restore").then(load)}>{t("استعادة الألوان الأصلية", "Restore original colors")}</button>
      </div>
      <p>{state.active ? `${t("المفعّل", "Active")}: ${state.active} · ` : ""}{state.status}</p>
      <table><tbody>{state.profiles.map(p => (
        <tr key={p.name}>
          <td><bdi>{p.name}</bdi></td><td><bdi>{p.exe}</bdi></td>
          <td>
            <button className="ghost" onClick={() => setForm(p)}>{t("تعديل", "Edit")}</button>{" "}
            <button className="ghost" onClick={() => invoke("color_apply", { name: p.name }).then(load)}>{t("تطبيق", "Apply")}</button>{" "}
            <button className="ghost" onClick={() => invoke("color_delete", { name: p.name }).then(load)}>{t("حذف", "Delete")}</button>
          </td>
        </tr>))}</tbody></table>
    </section>
  );
}
