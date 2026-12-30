import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Group = { name: string; cpu: number; mem: number; ids: [number, number][]; limit: string | null; safe: boolean; path: string | null; pid: number };
type Ask = { text: string; run: () => void } | null;

function Confirm({ ask, close, lang }: { ask: Ask; close: () => void; lang: number }) {
  if (!ask) return null;
  return (
    <div className="modal"><div>
      <p>{ask.text}</p>
      <button onClick={() => { ask.run(); close(); }}>{["نعم", "Yes"][lang]}</button>{" "}
      <button className="ghost" onClick={close}>{["إلغاء", "Cancel"][lang]}</button>
    </div></div>
  );
}

export function Processes({ lang }: { lang: number }) {
  const t = (ar: string, en: string) => (lang === 0 ? ar : en);
  const [groups, setGroups] = useState<Group[]>([]);
  const [message, setMessage] = useState("");
  const [search, setSearch] = useState("");
  const [cores, setCores] = useState(0);
  const [mb, setMb] = useState(0);
  const [ask, setAsk] = useState<Ask>(null);

  useEffect(() => {
    const load = () => invoke<{ groups: Group[]; message: string }>("snapshot")
      .then(s => { setGroups(s.groups); setMessage(s.message); }).catch(e => setMessage(String(e)));
    load();
    const timer = setInterval(load, 2000);
    return () => clearInterval(timer);
  }, []);

  return (
    <section>
      <div className="row">
        <input placeholder={t("بحث…", "Search…")} value={search} onChange={e => setSearch(e.target.value)} />
        <label>{t("حد الأنوية", "Core limit")} <input type="number" min={0} max={64} value={cores} onChange={e => setCores(+e.target.value)} /></label>
        <label>RAM MB <input type="number" min={0} step={100} value={mb} onChange={e => setMb(+e.target.value)} /></label>
      </div>
      <p>{message}</p>
      <table>
        <thead><tr><th>{t("التطبيق", "App")}</th><th>MB</th><th>CPU %</th><th>{t("حالة الحد", "Limit")}</th><th /></tr></thead>
        <tbody>
          {groups.filter(g => g.name.toLowerCase().includes(search.toLowerCase())).map(g => (
            <tr key={g.name}>
              <td><bdi>{g.name}</bdi> ({g.ids.length}) {!g.safe && "🔒"}<br /><small dir="ltr">PID {g.pid}{g.path ? ` · ${g.path}` : ""}</small></td><td>{g.mem}</td><td>{g.cpu.toFixed(1)}</td><td>{g.limit ?? "-"}</td>
              <td>
                <button className="ghost" disabled={!g.safe} onClick={() => setAsk({
                  text: `${g.name}: ${t("إنهاء التطبيق؟ قد تفقد العمل غير المحفوظ.", "End this app? Unsaved work may be lost.")}`,
                  run: () => invoke("kill", { name: g.name, ids: g.ids }),
                })}>{t("إنهاء", "End")}</button>{" "}
                <button className="ghost" disabled={!g.safe || (!g.limit && !cores && !mb)}
                  onClick={() => g.limit ? invoke("unlimit", { name: g.name }) : invoke("limit", { name: g.name, cores, mb })}>
                  {g.limit ? t("إزالة الحد", "Remove limit") : t("تحديد", "Set limit")}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <Confirm ask={ask} close={() => setAsk(null)} lang={lang} />
    </section>
  );
}

export function Tools({ lang }: { lang: number }) {
  const t = (ar: string, en: string) => (lang === 0 ? ar : en);
  const [status, setStatus] = useState("");
  const [files, setFiles] = useState<{ mb: number; path: string }[]>([]);
  const [busy, setBusy] = useState(false);
  const [ask, setAsk] = useState<Ask>(null);

  async function job(work: () => Promise<void>) {
    setBusy(true);
    setStatus(t("جار العمل…", "Working…"));
    try { await work(); } catch (e) { setStatus(String(e)); }
    setBusy(false);
  }
  const clean = () => job(async () => {
    const f = await invoke<{ count: number; mb: number; folder: string }>("find_temp");
    const info = `${f.count} · ${f.mb} MB · ${f.folder}`;
    setStatus(info);
    if (f.count) setAsk({
      text: `${t("حذف هذه الملفات نهائياً؟", "Permanently delete these files?")} ${info}`,
      run: () => job(async () => {
        const r = await invoke<{ deleted: number; skipped: number }>("delete_temp");
        setStatus(`${t("المحذوف / المتروك", "Deleted / skipped")}: ${r.deleted} / ${r.skipped}`);
      }),
    });
  });
  const big = () => job(async () => { setFiles(await invoke("big_files")); setStatus(""); });

  return (
    <section>
      <div className="row">
        <button disabled={busy} onClick={clean}>{t("تنظيف الملفات المؤقتة", "Clean temp files")}</button>
        <button disabled={busy} onClick={big}>{t("الملفات الكبيرة", "Large files")}</button>
        <button onClick={() => invoke("startup_apps").catch(e => setStatus(String(e)))}>{t("برامج الإقلاع", "Startup apps")}</button>
      </div>
      <p>{status}</p>
      {files.map(f => <div key={f.path}><bdi dir="ltr">{f.mb} MB — {f.path}</bdi></div>)}
      <Confirm ask={ask} close={() => setAsk(null)} lang={lang} />
    </section>
  );
}
