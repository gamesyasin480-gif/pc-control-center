import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { Processes, Tools } from "./Pages";
import { Games } from "./Games";
import { Updates } from "./Updates";
import "./style.css";

type Reading = { group: string; name: string; value: number | null; unit: string; source: string };

const words: Record<string, [string, string]> = {
  cpu: ["المعالج", "CPU"], ram: ["الذاكرة", "Memory"], core: ["الأنوية", "Cores"], disk: ["امتلاء الأقراص", "Disk space"],
  network: ["الشبكة", "Network"], gpu: ["كرت الشاشة", "GPU"], usage: ["الاستخدام", "Usage"], frequency: ["التردد", "Frequency"],
  temperature: ["الحرارة", "Temperature"], used: ["المستعمل", "Used"], total: ["الكلي", "Total"], download: ["التنزيل", "Download"],
  upload: ["الرفع", "Upload"], vram: ["ذاكرة الكرت", "VRAM"], power: ["الطاقة", "Power"], fan: ["المروحة", "Fan"],
};

function Spark({ data }: { data: number[] }) {
  const top = Math.max(...data, 1);
  const points = data.map((v, i) => `${(i * 59) / Math.max(data.length - 1, 1)},${40 - (v / top) * 38}`).join(" ");
  return <svg viewBox="0 0 59 40" preserveAspectRatio="none"><polyline points={points} vectorEffect="non-scaling-stroke" /></svg>;
}

function App() {
  const [data, setData] = useState<Reading[]>([]);
  const [history, setHistory] = useState<Record<string, number[]>>({});
  const [lang, setLang] = useState(0);
  const [error, setError] = useState("");
  const [page, setPage] = useState(0);
  const t = (key: string) => words[key]?.[lang] ?? key;

  useEffect(() => {
    const timer = setInterval(async () => {
      try {
        const next = await invoke<Reading[]>("readings");
        setData(next);
        setError("");
        setHistory(old => {
          const out = { ...old };
          for (const r of next) if (r.value !== null) out[r.group + r.name] = [...(old[r.group + r.name] ?? []), r.value].slice(-60);
          return out;
        });
      } catch (e) { setError(String(e)); }
    }, 1000);
    return () => clearInterval(timer);
  }, []);

  return (
    <main dir={lang === 0 ? "rtl" : "ltr"}>
      <header><h1>✦ PC Control Center</h1><button onClick={() => setLang(1 - lang)}>{lang === 0 ? "English" : "العربية"}</button></header>
      {error && <p role="alert">{error}</p>}
      <nav>{[["المراقبة", "Monitor"], ["العمليات", "Processes"], ["الأدوات", "Tools"], ["ألوان الألعاب", "Game colors"], ["الإعدادات", "Settings"]].map((p, i) => (
        <button key={i} className={page === i ? "" : "ghost"} onClick={() => setPage(i)}>{p[lang]}</button>))}</nav>
      {page === 1 && <Processes lang={lang} />}
      {page === 2 && <Tools lang={lang} />}
      {page === 3 && <Games lang={lang} />}
      <div hidden={page !== 4}><Updates lang={lang} /></div>
      {page === 0 && ["cpu", "gpu", "ram", "network", "disk", "core"].map(group => (
        <section key={group} className={group}>
          <h2>{t(group)}</h2>
          <div className="grid">
            {data.filter(r => r.group === group).map(r => (
              <article key={r.name} className={r.value === null ? "off" : ""}>
                <span><bdi>{t(r.name)}</bdi></span>
                {r.value === null ? <b>{lang === 0 ? "غير مدعوم" : "Not Supported"}</b>
                  : <b><bdi dir="ltr">{`${r.value.toFixed(r.unit === "MHz" ? 0 : 1)} ${r.unit}`}</bdi></b>}
                <small>{r.source}</small>
                {r.value !== null && <Spark data={history[r.group + r.name] ?? []} />}
              </article>
            ))}
          </div>
        </section>
      ))}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
