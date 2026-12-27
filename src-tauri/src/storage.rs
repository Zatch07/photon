use std::path::Path;
use std::sync::Mutex;

use chrono::Utc;
use data_encoding::HEXLOWER;
use iroh::{EndpointId, SecretKey};
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::models::{
    AppMode, AppSettings, Friend, FriendRequestRecord, IdentityInfo, InputPermissions,
    PresenceStatus, RequestDirection, RequestState, ResolutionPreset, StreamingSettings,
};

/// Maximum number of pending incoming friend requests allowed at once.
const MAX_PENDING_INCOMING_REQUESTS: i64 = 50;

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS identity (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    secret_hex  TEXT NOT NULL,
    endpoint_id TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    id                 INTEGER PRIMARY KEY CHECK (id = 1),
    username           TEXT NOT NULL,
    custom_relay_url   TEXT,
    bitrate_kbps       INTEGER NOT NULL DEFAULT 20000,
    resolution_width   INTEGER NOT NULL DEFAULT 1920,
    resolution_height  INTEGER NOT NULL DEFAULT 1080,
    fps                INTEGER NOT NULL DEFAULT 60,
    default_mode       TEXT NOT NULL DEFAULT 'client',
    max_host_sessions  INTEGER,
    gamepad_mode       TEXT NOT NULL DEFAULT 'auto',
    linux_capture      TEXT NOT NULL DEFAULT 'smart',
    client_mouse_mode  TEXT NOT NULL DEFAULT 'desktop',
    host_encoder       TEXT NOT NULL DEFAULT 'smart',
    close_to_tray         INTEGER NOT NULL DEFAULT 1,
    desktop_notifications INTEGER NOT NULL DEFAULT 1,
    client_video_codec    TEXT NOT NULL DEFAULT 'auto',
    macos_audio_mode      TEXT NOT NULL DEFAULT 'normal',
    updated_at            TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS friends (
    endpoint_id       TEXT PRIMARY KEY,
    username          TEXT NOT NULL,
    nickname          TEXT,
    added_at          TEXT NOT NULL,
    last_seen_at      TEXT,
    perm_gamepad      INTEGER NOT NULL DEFAULT 1,
    perm_mouse        INTEGER NOT NULL DEFAULT 1,
    perm_keyboard     INTEGER NOT NULL DEFAULT 1,
    auto_accept       INTEGER NOT NULL DEFAULT 0,
    pref_bitrate_kbps INTEGER,
    pref_res_width    INTEGER,
    pref_res_height   INTEGER,
    pref_fps          INTEGER
);

CREATE TABLE IF NOT EXISTS friend_requests (
    endpoint_id  TEXT PRIMARY KEY,
    username     TEXT NOT NULL,
    nickname     TEXT,
    direction    TEXT NOT NULL CHECK (direction IN ('incoming', 'outgoing')),
    state        TEXT NOT NULL CHECK (state IN ('pending', 'accepted', 'rejected')),
    created_at   TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS excluded_audio_apps (
    app_name    TEXT PRIMARY KEY,
    created_at  TEXT NOT NULL
);
"#;

/// Thread-safe SQLite persistence layer for identity, settings, friends,
/// friend requests, and PipeWire audio exclusion rules.
pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    /// Opens (or creates) the local SQLite database, applies the schema, and
    /// ensures a permanent `iroh::SecretKey` and default settings row exist.
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(path)?;
        restrict_file_permissions(path);
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA_SQL)?;

        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.migrate_friends_columns()?;
        storage.ensure_identity()?;
        storage.ensure_default_settings()?;
        Ok(storage)
    }

    fn migrate_friends_columns(&self) -> AppResult<()> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("PRAGMA table_info(friends)")?;
        let existing: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let additions = [
            ("nickname", "TEXT"),
            ("perm_gamepad", "INTEGER NOT NULL DEFAULT 1"),
            ("perm_mouse", "INTEGER NOT NULL DEFAULT 1"),
            ("perm_keyboard", "INTEGER NOT NULL DEFAULT 1"),
            ("auto_accept", "INTEGER NOT NULL DEFAULT 0"),
            ("pref_bitrate_kbps", "INTEGER"),
            ("pref_res_width", "INTEGER"),
            ("pref_res_height", "INTEGER"),
            ("pref_fps", "INTEGER"),
        ];
        for (col, ddl) in additions {
            if !existing.iter().any(|name| name == col) {
                conn.execute(&format!("ALTER TABLE friends ADD COLUMN {col} {ddl}"), [])?;
            }
        }

        let mut req_stmt = conn.prepare("PRAGMA table_info(friend_requests)")?;
        let req_cols: Vec<String> = req_stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(req_stmt);
        if !req_cols.iter().any(|name| name == "nickname") {
            conn.execute("ALTER TABLE friend_requests ADD COLUMN nickname TEXT", [])?;
        }

        let mut set_stmt = conn.prepare("PRAGMA table_info(settings)")?;
        let set_cols: Vec<String> = set_stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(set_stmt);
        if !set_cols.iter().any(|name| name == "max_host_sessions") {
            conn.execute("ALTER TABLE settings ADD COLUMN max_host_sessions INTEGER", [])?;
        }
        if !set_cols.iter().any(|name| name == "gamepad_mode") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN gamepad_mode TEXT NOT NULL DEFAULT 'auto'",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "linux_capture") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN linux_capture TEXT NOT NULL DEFAULT 'smart'",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "client_mouse_mode") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN client_mouse_mode TEXT NOT NULL DEFAULT 'desktop'",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "host_encoder") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN host_encoder TEXT NOT NULL DEFAULT 'smart'",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "close_to_tray") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN close_to_tray INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "desktop_notifications") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN desktop_notifications INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "client_video_codec") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN client_video_codec TEXT NOT NULL DEFAULT 'auto'",
                [],
            )?;
        }
        if !set_cols.iter().any(|name| name == "macos_audio_mode") {
            conn.execute(
                "ALTER TABLE settings ADD COLUMN macos_audio_mode TEXT NOT NULL DEFAULT 'normal'",
                [],
            )?;
        }
        Ok(())
    }

    fn lock_conn(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::Internal("Database mutex poisoned".into()))
    }

    fn ensure_identity(&self) -> AppResult<()> {
        let conn = self.lock_conn()?;
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM identity WHERE id = 1", [], |r| r.get(0))
            .optional()?;

        if exists.is_none() {
            let secret = SecretKey::generate();
            let secret_hex = HEXLOWER.encode(&secret.to_bytes());
            let endpoint_id = secret.public().to_string();
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO identity (id, secret_hex, endpoint_id, created_at) VALUES (1, ?1, ?2, ?3)",
                params![secret_hex, endpoint_id, now],
            )?;
        }
        Ok(())
    }

    fn ensure_default_settings(&self) -> AppResult<()> {
        let conn = self.lock_conn()?;
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM settings WHERE id = 1", [], |r| r.get(0))
            .optional()?;

        if exists.is_none() {
            let hostname = detect_hostname();
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO settings (id, username, custom_relay_url, bitrate_kbps, resolution_width, resolution_height, fps, default_mode, updated_at)
                 VALUES (1, ?1, NULL, 20000, 1920, 1080, 60, 'client', ?2)",
                params![hostname, now],
            )?;
        }
        Ok(())
    }

    /// Loads the persisted `iroh::SecretKey` for initializing the P2P Endpoint.
    pub fn load_secret_key(&self) -> AppResult<SecretKey> {
        let conn = self.lock_conn()?;
        let secret_hex: String =
            conn.query_row("SELECT secret_hex FROM identity WHERE id = 1", [], |r| {
                r.get(0)
            })?;
        let decoded = HEXLOWER
            .decode(secret_hex.as_bytes())
            .map_err(|e| AppError::Internal(format!("Corrupt stored secret key: {e}")))?;
        let bytes: [u8; 32] = decoded
            .try_into()
            .map_err(|_| AppError::Internal("Stored secret key must be 32 bytes".into()))?;
        Ok(SecretKey::from_bytes(&bytes))
    }

    /// Returns the public identity (`EndpointId` + current display username).
    pub fn get_identity(&self) -> AppResult<IdentityInfo> {
        let conn = self.lock_conn()?;
        let endpoint_id: String =
            conn.query_row("SELECT endpoint_id FROM identity WHERE id = 1", [], |r| {
                r.get(0)
            })?;
        let username: String =
            conn.query_row("SELECT username FROM settings WHERE id = 1", [], |r| {
                r.get(0)
            })?;
        Ok(IdentityInfo {
            endpoint_id,
            username,
        })
    }

    /// Returns full persisted application settings.
    pub fn get_settings(&self) -> AppResult<AppSettings> {
        let conn = self.lock_conn()?;
        let (username, custom_relay_url, bitrate_kbps, width, height, fps, mode_str, max_sessions, gamepad_mode, linux_capture, client_mouse_mode, host_encoder, close_to_tray, desktop_notifications, client_video_codec, macos_audio_mode): (
            String,
            Option<String>,
            u32,
            u32,
            u32,
            u32,
            String,
            Option<u32>,
            String,
            String,
            String,
            String,
            i64,
            i64,
            String,
            String,
        ) = conn.query_row(
            "SELECT username, custom_relay_url, bitrate_kbps, resolution_width, resolution_height, fps, default_mode, max_host_sessions, gamepad_mode, linux_capture, client_mouse_mode, host_encoder, close_to_tray, desktop_notifications, client_video_codec, macos_audio_mode
             FROM settings WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                    r.get(13)?,
                    r.get(14)?,
                    r.get(15)?,
                ))
            },
        )?;

        let mut stmt =
            conn.prepare("SELECT app_name FROM excluded_audio_apps ORDER BY app_name ASC")?;
        let excluded_audio_apps = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(AppSettings {
            username,
            custom_relay_url,
            streaming: StreamingSettings {
                bitrate_kbps,
                resolution: ResolutionPreset { width, height },
                fps,
            },
            excluded_audio_apps,
            default_mode: parse_mode(&mode_str),
            max_host_sessions: max_sessions.filter(|&n| n > 0).map(|n| n.clamp(1, 64)),
            gamepad_mode: normalize_gamepad_mode(&gamepad_mode),
            linux_capture: normalize_linux_capture(&linux_capture),
            client_mouse_mode: normalize_client_mouse_mode(&client_mouse_mode),
            host_encoder: normalize_host_encoder(&host_encoder),
            close_to_tray: close_to_tray != 0,
            desktop_notifications: desktop_notifications != 0,
            client_video_codec: normalize_client_video_codec(&client_video_codec),
            macos_audio_mode: normalize_macos_audio_mode(&macos_audio_mode),
        })
    }

    /// Validates and persists updated application settings.
    pub fn update_settings(&self, next: &AppSettings) -> AppResult<AppSettings> {
        let username = next.username.trim();
        if username.is_empty() {
            return Err(AppError::InvalidInput("Username cannot be empty".into()));
        }
        if username.chars().count() > 48 {
            return Err(AppError::InvalidInput(
                "Username must be 48 characters or fewer".into(),
            ));
        }

        let relay_url = next
            .custom_relay_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        if let Some(url) = &relay_url {
            if !url.starts_with("https://") && !url.starts_with("http://") {
                return Err(AppError::InvalidInput(
                    "Custom relay URL must start with https:// or http://".into(),
                ));
            }
        }

        let bitrate = next.streaming.bitrate_kbps.clamp(1_000, 150_000);
        let fps = next.streaming.fps.clamp(15, 240);
        let width = next.streaming.resolution.width.max(640);
        let height = next.streaming.resolution.height.max(360);
        let mode_str = mode_to_str(next.default_mode);
        let max_host_sessions = next.max_host_sessions.filter(|&n| n > 0).map(|n| n.clamp(1, 64));
        let gamepad_mode = normalize_gamepad_mode(&next.gamepad_mode);
        let linux_capture = normalize_linux_capture(&next.linux_capture);
        let client_mouse_mode = normalize_client_mouse_mode(&next.client_mouse_mode);
        let host_encoder = normalize_host_encoder(&next.host_encoder);
        let close_to_tray = if next.close_to_tray { 1i64 } else { 0i64 };
        let desktop_notifications = if next.desktop_notifications { 1i64 } else { 0i64 };
        let client_video_codec = normalize_client_video_codec(&next.client_video_codec);
        let macos_audio_mode = normalize_macos_audio_mode(&next.macos_audio_mode);
        let now = Utc::now().to_rfc3339();

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE settings
             SET username = ?1,
                 custom_relay_url = ?2,
                 bitrate_kbps = ?3,
                 resolution_width = ?4,
                 resolution_height = ?5,
                 fps = ?6,
                 default_mode = ?7,
                 max_host_sessions = ?8,
                 gamepad_mode = ?9,
                 linux_capture = ?10,
                 client_mouse_mode = ?11,
                 host_encoder = ?12,
                 close_to_tray = ?13,
                 desktop_notifications = ?14,
                 client_video_codec = ?15,
                 macos_audio_mode = ?16,
                 updated_at = ?17
             WHERE id = 1",
            params![username, relay_url, bitrate, width, height, fps, mode_str, max_host_sessions, gamepad_mode, linux_capture, client_mouse_mode, host_encoder, close_to_tray, desktop_notifications, client_video_codec, macos_audio_mode, now],
        )?;

        tx.execute("DELETE FROM excluded_audio_apps", [])?;
        for app in &next.excluded_audio_apps {
            let trimmed = app.trim();
            if !trimmed.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO excluded_audio_apps (app_name, created_at) VALUES (?1, ?2)",
                    params![trimmed, now],
                )?;
            }
        }
        tx.commit()?;
        drop(conn);

        self.get_settings()
    }

    /// Updates just the preferred Host/Client mode.
    pub fn set_default_mode(&self, mode: AppMode) -> AppResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE settings SET default_mode = ?1, updated_at = ?2 WHERE id = 1",
            params![mode_to_str(mode), now],
        )?;
        Ok(())
    }

    /// Returns all permanently saved (whitelisted) friends.
    pub fn list_friends(&self) -> AppResult<Vec<Friend>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT endpoint_id, username, nickname, added_at, last_seen_at,
                    perm_gamepad, perm_mouse, perm_keyboard, auto_accept,
                    pref_bitrate_kbps, pref_res_width, pref_res_height, pref_fps
             FROM friends ORDER BY LOWER(COALESCE(NULLIF(TRIM(nickname), ''), username)) ASC",
        )?;
        let rows = stmt
            .query_map([], row_to_friend)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Returns a single saved friend (with saved default permissions and auto-accept flag).
    pub fn get_friend(&self, endpoint_id: &str) -> AppResult<Option<Friend>> {
        let conn = self.lock_conn()?;
        let row = conn
            .query_row(
                "SELECT endpoint_id, username, nickname, added_at, last_seen_at,
                        perm_gamepad, perm_mouse, perm_keyboard, auto_accept,
                        pref_bitrate_kbps, pref_res_width, pref_res_height, pref_fps
                 FROM friends WHERE endpoint_id = ?1",
                params![endpoint_id],
                row_to_friend,
            )
            .optional()?;
        Ok(row)
    }

    /// Sets or clears a friend's local custom nickname (never overwritten by remote presence pings).
    pub fn update_friend_nickname(
        &self,
        endpoint_id: &str,
        raw_nickname: Option<&str>,
    ) -> AppResult<Friend> {
        let clean = normalize_nickname(raw_nickname);
        let conn = self.lock_conn()?;
        let updated = conn.execute(
            "UPDATE friends SET nickname = ?1 WHERE endpoint_id = ?2",
            params![clean, endpoint_id],
        )?;
        if updated == 0 {
            return Err(AppError::NotFound("Friend not found in whitelist".into()));
        }
        drop(conn);
        self.get_friend(endpoint_id)?
            .ok_or_else(|| AppError::NotFound("Friend not found in whitelist".into()))
    }

    /// Saves default input permissions and trusted auto-accept setting for a friend.
    pub fn update_friend_permissions(
        &self,
        endpoint_id: &str,
        permissions: InputPermissions,
        auto_accept: bool,
    ) -> AppResult<Friend> {
        let conn = self.lock_conn()?;
        let updated = conn.execute(
            "UPDATE friends
             SET perm_gamepad = ?1,
                 perm_mouse = ?2,
                 perm_keyboard = ?3,
                 auto_accept = ?4
             WHERE endpoint_id = ?5",
            params![
                permissions.gamepad as i64,
                permissions.mouse as i64,
                permissions.keyboard as i64,
                auto_accept as i64,
                endpoint_id
            ],
        )?;
        if updated == 0 {
            return Err(AppError::NotFound("Friend not found in whitelist".into()));
        }
        drop(conn);
        self.get_friend(endpoint_id)?
            .ok_or_else(|| AppError::NotFound("Friend not found in whitelist".into()))
    }

    /// Saves or clears a friend's custom streaming quality profile.
    pub fn update_friend_streaming_profile(
        &self,
        endpoint_id: &str,
        profile: Option<&StreamingSettings>,
    ) -> AppResult<Friend> {
        let (bitrate, width, height, fps) = match profile {
            Some(p) => (
                Some(p.bitrate_kbps.clamp(1_000, 150_000)),
                Some(p.resolution.width.max(640)),
                Some(p.resolution.height.max(360)),
                Some(p.fps.clamp(15, 240)),
            ),
            None => (None, None, None, None),
        };
        let conn = self.lock_conn()?;
        let updated = conn.execute(
            "UPDATE friends
             SET pref_bitrate_kbps = ?1,
                 pref_res_width = ?2,
                 pref_res_height = ?3,
                 pref_fps = ?4
             WHERE endpoint_id = ?5",
            params![bitrate, width, height, fps, endpoint_id],
        )?;
        if updated == 0 {
            return Err(AppError::NotFound("Friend not found in whitelist".into()));
        }
        drop(conn);
        self.get_friend(endpoint_id)?
            .ok_or_else(|| AppError::NotFound("Friend not found in whitelist".into()))
    }

    /// Checks whether an `EndpointId` is in the strict saved-friends whitelist.
    pub fn is_friend(&self, endpoint_id: &str) -> AppResult<bool> {
        let conn = self.lock_conn()?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM friends WHERE endpoint_id = ?1",
                params![endpoint_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Removes a friend from the whitelist.
    pub fn remove_friend(&self, endpoint_id: &str) -> AppResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM friends WHERE endpoint_id = ?1",
            params![endpoint_id],
        )?;
        Ok(())
    }

    /// Lists all pending incoming and outgoing friend requests.
    pub fn list_friend_requests(&self) -> AppResult<Vec<FriendRequestRecord>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT endpoint_id, username, direction, state, created_at
             FROM friend_requests
             WHERE state = 'pending'
             ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let dir_str: String = r.get(2)?;
                let state_str: String = r.get(3)?;
                Ok(FriendRequestRecord {
                    endpoint_id: r.get(0)?,
                    username: r.get(1)?,
                    direction: parse_direction(&dir_str),
                    state: parse_request_state(&state_str),
                    created_at: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Queues a validated outgoing friend request locally.
    /// Actual network delivery over `/stream-app/control/1` is wired in Phase 2.
    pub fn create_outgoing_friend_request(
        &self,
        raw_endpoint_id: &str,
        alias: Option<&str>,
    ) -> AppResult<FriendRequestRecord> {
        let endpoint_id = validate_endpoint_id(raw_endpoint_id)?;

        let my_id = self.get_identity()?.endpoint_id;
        if endpoint_id == my_id {
            return Err(AppError::InvalidInput(
                "You cannot add your own EndpointId as a friend".into(),
            ));
        }

        if self.is_friend(&endpoint_id)? {
            return Err(AppError::Conflict(
                "This EndpointId is already in your friends list".into(),
            ));
        }

        let custom_nickname = normalize_nickname(alias);
        let display_name = custom_nickname
            .clone()
            .unwrap_or_else(|| short_id(&endpoint_id));
        let now = Utc::now().to_rfc3339();

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO friend_requests (endpoint_id, username, nickname, direction, state, created_at)
             VALUES (?1, ?2, ?3, 'outgoing', 'pending', ?4)
             ON CONFLICT(endpoint_id) DO UPDATE SET
               username = excluded.username,
               nickname = excluded.nickname,
               direction = 'outgoing',
               state = 'pending',
               created_at = excluded.created_at",
            params![endpoint_id, display_name, custom_nickname, now],
        )?;

        Ok(FriendRequestRecord {
            endpoint_id,
            username: display_name,
            direction: RequestDirection::Outgoing,
            state: RequestState::Pending,
            created_at: now,
        })
    }

    /// Accepts a pending friend request and moves the peer permanently into `friends`.
    /// Optional `alias` sets a local custom nickname that persists across presence pings.
    pub fn accept_friend_request(
        &self,
        endpoint_id: &str,
        alias: Option<&str>,
    ) -> AppResult<Friend> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        let row: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT username, nickname FROM friend_requests WHERE endpoint_id = ?1 AND state = 'pending'",
                params![endpoint_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let (remote_username, stored_nickname) = row.ok_or_else(|| {
            AppError::NotFound(format!("No pending friend request for {endpoint_id}"))
        })?;
        let nickname = normalize_nickname(alias).or_else(|| normalize_nickname(stored_nickname.as_deref()));

        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO friends (endpoint_id, username, nickname, added_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, NULL)
             ON CONFLICT(endpoint_id) DO UPDATE SET
               username = excluded.username,
               nickname = COALESCE(excluded.nickname, friends.nickname)",
            params![endpoint_id, remote_username, nickname, now],
        )?;
        tx.execute(
            "UPDATE friend_requests SET state = 'accepted' WHERE endpoint_id = ?1",
            params![endpoint_id],
        )?;
        tx.commit()?;
        drop(conn);

        self.get_friend(endpoint_id)?
            .ok_or_else(|| AppError::Internal("Accepted friend missing from database".into()))
    }

    /// Rejects or cancels a pending friend request.
    pub fn reject_friend_request(&self, endpoint_id: &str) -> AppResult<()> {
        let conn = self.lock_conn()?;
        let updated = conn.execute(
            "UPDATE friend_requests SET state = 'rejected' WHERE endpoint_id = ?1 AND state = 'pending'",
            params![endpoint_id],
        )?;
        if updated == 0 {
            return Err(AppError::NotFound(format!(
                "No pending friend request for {endpoint_id}"
            )));
        }
        Ok(())
    }

    /// Records a verified incoming `FriendRequest` from a remote peer.
    /// Returns `Some(record)` when stored/updated, or `None` if already friends.
    pub fn upsert_incoming_friend_request(
        &self,
        raw_endpoint_id: &str,
        raw_username: &str,
    ) -> AppResult<Option<FriendRequestRecord>> {
        let endpoint_id = validate_endpoint_id(raw_endpoint_id)?;
        if self.is_friend(&endpoint_id)? {
            return Ok(None);
        }

        let username = sanitize_username(raw_username, &endpoint_id);
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;

        // Allow updating an existing pending request from the same peer, otherwise cap total pending incoming.
        let already_exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM friend_requests WHERE endpoint_id = ?1 AND direction = 'incoming' AND state = 'pending'",
                params![endpoint_id],
                |r| r.get(0),
            )
            .optional()?;

        if already_exists.is_none() {
            let pending_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM friend_requests WHERE direction = 'incoming' AND state = 'pending'",
                [],
                |r| r.get(0),
            )?;
            if pending_count >= MAX_PENDING_INCOMING_REQUESTS {
                return Err(AppError::Conflict(
                    "Pending incoming friend request limit reached".into(),
                ));
            }
        }

        conn.execute(
            "INSERT INTO friend_requests (endpoint_id, username, direction, state, created_at)
             VALUES (?1, ?2, 'incoming', 'pending', ?3)
             ON CONFLICT(endpoint_id) DO UPDATE SET
               username = excluded.username,
               direction = 'incoming',
               state = 'pending',
               created_at = excluded.created_at",
            params![endpoint_id, username, now],
        )?;

        Ok(Some(FriendRequestRecord {
            endpoint_id,
            username,
            direction: RequestDirection::Incoming,
            state: RequestState::Pending,
            created_at: now,
        }))
    }

    /// Returns `true` if there is a pending outgoing request for `endpoint_id`.
    pub fn has_pending_outgoing_request(&self, endpoint_id: &str) -> AppResult<bool> {
        let conn = self.lock_conn()?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM friend_requests
                 WHERE endpoint_id = ?1 AND direction = 'outgoing' AND state = 'pending'",
                params![endpoint_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Promotes a pending outgoing friend request into `friends` upon receiving
    /// a verified `FriendAccept` over `/stream-app/control/1`.
    /// Preserves any optional nickname typed when sending the request.
    pub fn accept_friend_from_peer(
        &self,
        endpoint_id: &str,
        raw_username: &str,
    ) -> AppResult<Option<Friend>> {
        let remote_username = sanitize_username(raw_username, endpoint_id);
        let now = Utc::now().to_rfc3339();
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        let existing: Option<Option<String>> = tx
            .query_row(
                "SELECT nickname FROM friend_requests
                 WHERE endpoint_id = ?1 AND direction = 'outgoing' AND state = 'pending'",
                params![endpoint_id],
                |r| r.get(0),
            )
            .optional()?;

        let Some(stored_nickname) = existing else {
            return Ok(None);
        };
        let nickname = normalize_nickname(stored_nickname.as_deref());

        tx.execute(
            "INSERT INTO friends (endpoint_id, username, nickname, added_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(endpoint_id) DO UPDATE SET
               username = excluded.username,
               nickname = COALESCE(excluded.nickname, friends.nickname),
               last_seen_at = excluded.last_seen_at",
            params![endpoint_id, remote_username, nickname, now],
        )?;
        tx.execute(
            "UPDATE friend_requests SET state = 'accepted' WHERE endpoint_id = ?1",
            params![endpoint_id],
        )?;
        tx.commit()?;
        drop(conn);

        let mut friend = self.get_friend(endpoint_id)?;
        if let Some(f) = friend.as_mut() {
            f.status = PresenceStatus::Online;
        }
        Ok(friend)
    }

    /// Updates `last_seen_at` (and the peer's remote system `username`), while
    /// preserving any local custom `nickname`. Returns the effective display name.
    pub fn touch_friend_last_seen(
        &self,
        endpoint_id: &str,
        raw_username: Option<&str>,
    ) -> AppResult<Option<String>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        if let Some(name) = raw_username.map(str::trim).filter(|s| !s.is_empty()) {
            let clean = name.chars().take(48).collect::<String>();
            conn.execute(
                "UPDATE friends SET last_seen_at = ?1, username = ?2 WHERE endpoint_id = ?3",
                params![now, clean, endpoint_id],
            )?;
        } else {
            conn.execute(
                "UPDATE friends SET last_seen_at = ?1 WHERE endpoint_id = ?2",
                params![now, endpoint_id],
            )?;
        }
        let display: Option<String> = conn
            .query_row(
                "SELECT COALESCE(NULLIF(TRIM(nickname), ''), username) FROM friends WHERE endpoint_id = ?1",
                params![endpoint_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(display)
    }

    /// Updates a single PipeWire app audio exclusion rule.
    pub fn set_audio_app_excluded(&self, app_name: &str, excluded: bool) -> AppResult<Vec<String>> {
        let trimmed = app_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput("Audio app name cannot be empty".into()));
        }

        let conn = self.lock_conn()?;
        if excluded {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT OR IGNORE INTO excluded_audio_apps (app_name, created_at) VALUES (?1, ?2)",
                params![trimmed, now],
            )?;
        } else {
            conn.execute(
                "DELETE FROM excluded_audio_apps WHERE LOWER(app_name) = LOWER(?1)",
                params![trimmed],
            )?;
        }
        drop(conn);

        Ok(self.get_settings()?.excluded_audio_apps)
    }
}

/// Validates a user-pasted `iroh::EndpointId` string.
pub fn validate_endpoint_id(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "EndpointId cannot be empty".into(),
        ));
    }
    let parsed: EndpointId = trimmed
        .parse()
        .map_err(|e| AppError::InvalidInput(format!("Invalid iroh EndpointId: {e}")))?;
    Ok(parsed.to_string())
}

fn detect_hostname() -> String {
    let raw = gethostname::gethostname();
    let name = raw.to_string_lossy().trim().to_owned();
    if name.is_empty() {
        "photon-pc".to_owned()
    } else {
        name
    }
}

fn short_id(endpoint_id: &str) -> String {
    if endpoint_id.len() > 12 {
        format!("{}…{}", &endpoint_id[..6], &endpoint_id[endpoint_id.len() - 4..])
    } else {
        endpoint_id.to_owned()
    }
}

fn sanitize_username(raw: &str, endpoint_id: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        short_id(endpoint_id)
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn normalize_nickname(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(48).collect())
}

fn row_to_friend(r: &rusqlite::Row<'_>) -> rusqlite::Result<Friend> {
    let remote_username: String = r.get(1)?;
    let nickname: Option<String> = r.get(2)?;
    let clean_nick = normalize_nickname(nickname.as_deref());
    let display_name = clean_nick
        .clone()
        .unwrap_or_else(|| remote_username.clone());
    Ok(Friend {
        endpoint_id: r.get(0)?,
        username: display_name,
        nickname: clean_nick,
        remote_username,
        status: PresenceStatus::Offline,
        latency_ms: None,
        added_at: r.get(3)?,
        last_seen_at: r.get(4)?,
        default_permissions: InputPermissions {
            gamepad: r.get::<_, i64>(5)? != 0,
            mouse: r.get::<_, i64>(6)? != 0,
            keyboard: r.get::<_, i64>(7)? != 0,
        },
        auto_accept: r.get::<_, i64>(8)? != 0,
        streaming_profile: match (
            r.get::<_, Option<u32>>(9)?,
            r.get::<_, Option<u32>>(10)?,
            r.get::<_, Option<u32>>(11)?,
            r.get::<_, Option<u32>>(12)?,
        ) {
            (Some(bitrate_kbps), Some(width), Some(height), Some(fps)) => Some(StreamingSettings {
                bitrate_kbps,
                resolution: ResolutionPreset { width, height },
                fps,
            }),
            _ => None,
        },
        peer_os: None,
    })
}

fn normalize_gamepad_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x360" => "x360".to_owned(),
        "ds4" => "ds4".to_owned(),
        _ => "auto".to_owned(),
    }
}

fn normalize_linux_capture(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "kms" => "kms".to_owned(),
        "auto" => "auto".to_owned(),
        "wlr" => "wlr".to_owned(),
        "kwin" => "kwin".to_owned(),
        "x11" => "x11".to_owned(),
        "portal" => "portal".to_owned(),
        "nvfbc" => "nvfbc".to_owned(),
        _ => "smart".to_owned(),
    }
}

fn normalize_client_mouse_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "game" => "game".to_owned(),
        _ => "desktop".to_owned(),
    }
}

fn normalize_client_video_codec(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "h.264" | "h264" => "H.264".to_owned(),
        "hevc" | "h265" | "h.265" => "HEVC".to_owned(),
        "av1" => "AV1".to_owned(),
        _ => "auto".to_owned(),
    }
}

fn normalize_macos_audio_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "blackhole" | "blackhole2ch" | "blackhole 2ch" => "blackhole".to_owned(),
        _ => "normal".to_owned(),
    }
}

fn normalize_host_encoder(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => "auto".to_owned(),
        "vaapi" => "vaapi".to_owned(),
        "nvenc" => "nvenc".to_owned(),
        "vulkan" => "vulkan".to_owned(),
        "software" => "software".to_owned(),
        _ => "smart".to_owned(),
    }
}

fn mode_to_str(mode: AppMode) -> &'static str {
    match mode {
        AppMode::Host => "host",
        AppMode::Client => "client",
    }
}

fn parse_mode(value: &str) -> AppMode {
    match value {
        "host" => AppMode::Host,
        _ => AppMode::Client,
    }
}

fn parse_direction(value: &str) -> RequestDirection {
    match value {
        "outgoing" => RequestDirection::Outgoing,
        _ => RequestDirection::Incoming,
    }
}

fn parse_request_state(value: &str) -> RequestState {
    match value {
        "accepted" => RequestState::Accepted,
        "rejected" => RequestState::Rejected,
        _ => RequestState::Pending,
    }
}

/// Restricts sensitive local files (`photon.db`) to owner read/write (`0600`) on Unix.
#[cfg(unix)]
fn restrict_file_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict_file_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_custom_nicknames_across_accept_and_presence_updates() {
        let dir = std::env::temp_dir().join(format!("photon-nick-test-{}", Utc::now().timestamp_nanos_opt().unwrap_or(0)));
        let db_path = dir.join("photon.db");
        let storage = Storage::open(&db_path).expect("open temp db");

        let peer_id = SecretKey::generate().public().to_string();
        storage
            .create_outgoing_friend_request(&peer_id, Some("Living Room Rig"))
            .expect("create outgoing request");

        let accepted = storage
            .accept_friend_from_peer(&peer_id, "DESKTOP-XYZ99")
            .expect("accept from peer")
            .expect("friend created");
        assert_eq!(accepted.username, "Living Room Rig");
        assert_eq!(accepted.nickname.as_deref(), Some("Living Room Rig"));
        assert_eq!(accepted.remote_username, "DESKTOP-XYZ99");

        // Simulated PresencePong with remote system name must NOT clobber nickname.
        let effective = storage
            .touch_friend_last_seen(&peer_id, Some("DESKTOP-RENAMED"))
            .expect("touch last seen");
        assert_eq!(effective.as_deref(), Some("Living Room Rig"));

        let fetched = storage.get_friend(&peer_id).unwrap().unwrap();
        assert_eq!(fetched.username, "Living Room Rig");
        assert_eq!(fetched.remote_username, "DESKTOP-RENAMED");

        // Clearing nickname falls back to latest remote system hostname.
        let cleared = storage
            .update_friend_nickname(&peer_id, Some("   "))
            .expect("clear nickname");
        assert_eq!(cleared.nickname, None);
        assert_eq!(cleared.username, "DESKTOP-RENAMED");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
