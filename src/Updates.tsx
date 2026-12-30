import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Found = { version: string; notes: string | null } | null;

export function Updates({ lang }: { lang: number }) {
  const t = (ar: string, en: string) => (lang === 0 ? ar : en);
  const [version, setVersion] = useState("");
  const [found, setFound] = useState<Found>(null);
  const [status, setStatus] = useState("");
  const [progress, setProgress] = useState(0);
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [auto, setAuto] = useState(localStorage.getItem("auto") !== "0");
  const [checked, setChecked] = useState(localStorage.getItem("checked") ?? "-");

  const fail = (e: unknown) => setStatus(String(e) === "not-configured"
    ? t("التحديثات غير مُعدّة بعد: ينقص المستودع والمفتاح العام.", "Updates are not set up yet: repository and public key are missing.")
    : String(e));

  async function download() {
    const timer = setInterval(async () => {
      const [done, total] = await invoke<[number, number]>("update_progress");
      if (total) setProgress(done / total);
    }, 300);
    try { await invoke("update_download"); setReady(true); setProgress(1); } finally { clearInterval(timer); }
  }

  async function check(automatic: boolean) {
    setBusy(true);
    try {
      const next = await invoke<Found>("update_check");
      setFound(next);
      setReady(false);
      const now = new Date().toLocaleString();
      localStorage.setItem("checked", now);
      setChecked(now);
      setStatus(next ? `${t("إصدار جديد", "New version")}: ${next.version}` : t("لا يوجد تحديث", "No update"));
      if (next && automatic) await download();
    } catch (e) { fail(e); }
    setBusy(false);
  }

  async function install() {
    setBusy(true);
    try {
      if (!ready) await download();
      else await invoke("update_install");
    } catch (e) { fail(e); }
    setBusy(false);
  }

  useEffect(() => {
    invoke<string>("version").then(setVersion);
    if (auto) check(true);
  }, []);

  return (
    <section>
      <h2>{t("التحديثات", "Updates")}</h2>
      <p>{t("الإصدار الحالي", "Current version")}: <b>{version}</b> · {t("آخر فحص", "Last checked")}: {checked}</p>
      <div className="row">
        <button disabled={busy} onClick={() => check(false)}>{t("فحص التحديثات", "Check for updates")}</button>
        <button disabled={busy || !found} onClick={install}>
          {ready ? t("تثبيت وإعادة التشغيل", "Install and restart") : t("تحميل", "Download")}
        </button>
        <label><input type="checkbox" checked={auto} onChange={e => { setAuto(e.target.checked); localStorage.setItem("auto", e.target.checked ? "1" : "0"); }} /> {t("تحديثات تلقائية", "Automatic updates")}</label>
      </div>
      <progress max={1} value={progress} style={{ width: "100%" }} />
      <p>{status}</p>
      <p style={{ whiteSpace: "pre-wrap" }}>{found?.notes}</p>
    </section>
  );
}
