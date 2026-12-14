/** Constants and the pre-paint script shared by the server layout and lib/theme.ts. */
export const THEME_STORAGE_KEY = "stackspan-theme";
export const THEME_EVENT = "stackspan-theme-change";

/**
 * Runs in <head> before first paint, so the page never flashes the wrong theme.
 * It also follows OS changes while the preference is "system".
 */
export const themeScript = `(function(){
  var k=${JSON.stringify(THEME_STORAGE_KEY)}, e=${JSON.stringify(THEME_EVENT)}, root=document.documentElement;
  var q=window.matchMedia("(prefers-color-scheme: dark)");
  function pref(){ try { return localStorage.getItem(k) || "system"; } catch(_) { return "system"; } }
  function apply(){
    var p=pref(), dark=p==="dark"||(p==="system"&&q.matches);
    root.dataset.theme=dark?"dark":"light"; root.dataset.themePreference=p;
    window.dispatchEvent(new Event(e));
  }
  apply();
  q.addEventListener("change", function(){ if(pref()==="system") apply(); });
  window.__stackspanApplyTheme=apply;
})();`;
