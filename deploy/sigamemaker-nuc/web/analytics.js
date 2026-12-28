// The editor must remain usable even if the analytics script is blocked.
const counter = 115554112;
const origin = 'https://sigamemaker.cc';
const goals = new Set(['pack_create','pack_import','draft_resume','pack_export','merge_export']);

export function initAnalytics(win, doc) {
 const ignore = () => {};
 try {
  if (win.location.origin !== origin || !['/','/index.html','/about','/about/','/about/index.html'].includes(win.location.pathname)
   || win.navigator.doNotTrack === '1' || win.doNotTrack === '1' || win.navigator.globalPrivacyControl === true) return ignore;
  let active = true;
  if (!win.ym) {
   win.ym = function () { (win.ym.a ||= []).push(arguments); };
   win.ym.l = Date.now();
  }
  const script = doc.createElement('script');
  script.async = true;
  script.src = 'https://mc.yandex.ru/metrika/tag.js?id=' + counter;
  script.onerror = () => { active = false; };
  win.ym(counter, 'init', {defer:true, clickmap:false, trackLinks:false, trackHash:false, webvisor:false,
   ecommerce:false, sendTitle:false, disableYtm:true, accurateTrackBounce:true});
  // No search/hash, draft names, document title or full referring URL.
  let referer = '';
  try { const url = new URL(doc.referrer); if (['http:','https:'].includes(url.protocol)) referer = url.origin + '/'; } catch {}
  win.ym(counter, 'hit', origin + (win.location.pathname.startsWith('/about') ? '/about/' : '/'), {referer});
  doc.head.append(script);
  return goal => {
   if (!active || !goals.has(goal)) return;
   try { win.ym(counter, 'reachGoal', goal); } catch {}
  };
 } catch { return ignore; }
}

export const trackGoal = typeof window === 'undefined' ? () => {} : initAnalytics(window, document);
