// Lightweight wrapper around Tauri v2 global IPC (`withGlobalTauri: true`).
const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;

async function invoke(cmd, args = {}) {
  if (!tauriCore?.invoke) {
    throw new Error("Tauri IPC bridge is unavailable. Launch Photon via `npm run tauri dev`.");
  }
  return tauriCore.invoke(cmd, args);
}

export async function listenEvent(eventName, handler) {
  if (!tauriEvent?.listen) return () => {};
  return tauriEvent.listen(eventName, (event) => handler(event.payload));
}

export const api = {
  getBootstrap: () => invoke("get_bootstrap"),
  getIdentity: () => invoke("get_identity"),
  getNetworkStatus: () => invoke("get_network_status"),
  setMode: (mode) => invoke("set_mode", { mode }),

  listFriends: () => invoke("list_friends"),
  refreshPresence: () => invoke("refresh_presence"),
  pingFriend: (endpointId) => invoke("ping_friend", { endpointId }),
  removeFriend: (endpointId) => invoke("remove_friend", { endpointId }),
  updateFriendPermissions: (endpointId, permissions, autoAccept) =>
    invoke("update_friend_permissions", { endpointId, permissions, autoAccept }),
  updateFriendNickname: (endpointId, nickname) =>
    invoke("update_friend_nickname", { endpointId, nickname: nickname || null }),
  updateFriendStreamingProfile: (endpointId, profile) =>
    invoke("update_friend_streaming_profile", { endpointId, profile: profile || null }),

  listFriendRequests: () => invoke("list_friend_requests"),
  sendFriendRequest: (endpointId, alias) =>
    invoke("send_friend_request", { endpointId, alias: alias || null }),
  retryFriendRequest: (endpointId) => invoke("retry_friend_request", { endpointId }),
  acceptFriendRequest: (endpointId, alias) =>
    invoke("accept_friend_request", { endpointId, alias: alias || null }),
  rejectFriendRequest: (endpointId) => invoke("reject_friend_request", { endpointId }),

  getSettings: () => invoke("get_settings"),
  updateSettings: (settings) => invoke("update_settings", { settings }),
  getAutostart: () => invoke("get_autostart"),
  setAutostart: (enabled) => invoke("set_autostart", { enabled }),

  listAudioApps: () => invoke("list_audio_apps"),
  setAudioAppExcluded: (appName, excluded) =>
    invoke("set_audio_app_excluded", { appName, excluded }),

  sendSessionRequest: (endpointId) => invoke("send_session_request", { endpointId }),
  respondSessionRequest: (sessionId, accepted, permissions) =>
    invoke("respond_session_request", { sessionId, accepted, permissions }),
  reportClientInput: (activity) => invoke("report_client_input", { activity }),
  sendChatMessage: (text) => invoke("send_chat_message", { text }),
  updateLivePermissions: (permissions) => invoke("update_live_permissions", { permissions }),
  stopSession: (peerEndpointId) =>
    invoke("stop_session", { peerEndpointId: peerEndpointId || null }),

  getDependencyStatus: () => invoke("get_dependency_status"),
  installDependencies: () => invoke("install_dependencies"),
  grantSunshineKms: () => invoke("grant_sunshine_kms"),
  installBlackhole2ch: () => invoke("install_blackhole_2ch"),
  requestMacosInputPermission: () => invoke("request_macos_input_permission"),
  installPatchedSunshine: () => invoke("install_patched_sunshine"),
  checkPortConflict: () => invoke("check_port_conflict"),
  stopConflictingSunshine: () => invoke("stop_conflicting_sunshine"),

  checkForUpdates: () => invoke("check_for_updates"),
  installUpdate: (assetUrl, assetName) => invoke("install_update", { assetUrl, assetName }),

  getLogs: () => invoke("get_logs"),
  clearLogs: () => invoke("clear_logs"),
};
