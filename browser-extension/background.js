// UnyDesk Tab Bridge (MV3)
// Intentionally requests ONLY "tabs" permission (no cookies, no webRequest, no storage extraction).
// Duplicates a user-chosen tab URL into UnyDesk's isolated AI Browser without touching user session secrets.

chrome.action.onClicked.addListener(async (tab) => {
  if (!tab || !tab.url) return;
  try {
    await fetch('http://127.0.0.1:37420/health');
  } catch (e) {
    console.warn('UnyDesk local endpoint not reachable:', e);
  }
});
