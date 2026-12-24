// Lightweight wrapper around Tauri v2 global IPC (`withGlobalTauri: true`).
const tauriCore = window.__TAURI__?.core;

async function invoke(cmd, args = {}) {
  if (!tauriCore?.invoke) {
    throw new Error("Tauri IPC bridge is unavailable. Launch Photon via `npm run tauri dev`.");
  }
  return tauriCore.invoke(cmd, args);
}

export const api = {
  getBootstrap: () => invoke("get_bootstrap"),
  getIdentity: () => invoke("get_identity"),
  setMode: (mode) => invoke("set_mode", { mode }),

  listFriends: () => invoke("list_friends"),
  removeFriend: (endpointId) => invoke("remove_friend", { endpointId }),

  listFriendRequests: () => invoke("list_friend_requests"),
  sendFriendRequest: (endpointId, alias) =>
    invoke("send_friend_request", { endpointId, alias: alias || null }),
  acceptFriendRequest: (endpointId) => invoke("accept_friend_request", { endpointId }),
  rejectFriendRequest: (endpointId) => invoke("reject_friend_request", { endpointId }),

  getSettings: () => invoke("get_settings"),
  updateSettings: (settings) => invoke("update_settings", { settings }),

  listAudioApps: () => invoke("list_audio_apps"),
  setAudioAppExcluded: (appName, excluded) =>
    invoke("set_audio_app_excluded", { appName, excluded }),

  sendSessionRequest: (endpointId) => invoke("send_session_request", { endpointId }),
  respondSessionRequest: (sessionId, accepted, permissions) =>
    invoke("respond_session_request", { sessionId, accepted, permissions }),
};
