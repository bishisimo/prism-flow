use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection};

use crate::error::{AppError, AppResult};
use crate::models::{RequestLogDetailPayload, RequestLogEntry};

pub const MAX_LOGS: usize = 500;
const SCHEMA_VERSION: i32 = 2;

const LOG_SELECT: &str = "
    SELECT
        id, timestamp, method, path, client, workspace,
        profile_id, provider_id, model, status, latency_ms,
        error, input_tokens, output_tokens, total_tokens,
        cache_read_tokens, cache_write_tokens, estimated_cost_usd,
        conversation_key, message_count, turn_number, is_multi_turn
    FROM request_logs
";

pub struct LogStore {
    conn: Mutex<Connection>,
}

impl LogStore {
    pub fn open(db_path: impl AsRef<Path>) -> AppResult<Self> {
        if let Some(parent) = db_path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(db_path.as_ref())?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS request_logs (
                id TEXT PRIMARY KEY,
                timestamp TEXT NOT NULL,
                method TEXT NOT NULL,
                path TEXT NOT NULL,
                client TEXT,
                workspace TEXT,
                profile_id TEXT,
                provider_id TEXT,
                model TEXT,
                status INTEGER NOT NULL,
                latency_ms INTEGER NOT NULL,
                error TEXT,
                input_tokens INTEGER,
                output_tokens INTEGER,
                total_tokens INTEGER,
                conversation_key TEXT,
                message_count INTEGER NOT NULL DEFAULT 0,
                turn_number INTEGER NOT NULL DEFAULT 0,
                is_multi_turn INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_request_logs_timestamp
                ON request_logs(timestamp DESC);

            CREATE TABLE IF NOT EXISTS request_log_details (
                log_id TEXT PRIMARY KEY,
                detail_json TEXT NOT NULL,
                FOREIGN KEY (log_id) REFERENCES request_logs(id) ON DELETE CASCADE
            );
            ",
        )?;
        migrate(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn append(&self, entry: &RequestLogEntry, detail: &RequestLogDetailPayload) -> AppResult<()> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "
            INSERT INTO request_logs (
                id, timestamp, method, path, client, workspace,
                profile_id, provider_id, model, status, latency_ms,
                error, input_tokens, output_tokens, total_tokens,
                cache_read_tokens, cache_write_tokens, estimated_cost_usd,
                conversation_key, message_count, turn_number, is_multi_turn
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)
            ",
            params![
                entry.id,
                entry.timestamp,
                entry.method,
                entry.path,
                entry.client,
                entry.workspace,
                entry.profile_id,
                entry.provider_id,
                entry.model,
                entry.status,
                entry.latency_ms,
                entry.error,
                entry.input_tokens,
                entry.output_tokens,
                entry.total_tokens,
                entry.cache_read_tokens,
                entry.cache_write_tokens,
                entry.estimated_cost_usd,
                entry.conversation_key,
                entry.message_count,
                entry.turn_number,
                entry.is_multi_turn as i64,
            ],
        )?;
        let detail_json = serde_json::to_string(detail)?;
        tx.execute(
            "INSERT INTO request_log_details (log_id, detail_json) VALUES (?1, ?2)",
            params![entry.id, detail_json],
        )?;
        tx.commit()?;
        Self::trim(&conn, MAX_LOGS)?;
        Ok(())
    }

    pub fn list(&self, limit: usize) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!("{LOG_SELECT} ORDER BY timestamp DESC LIMIT ?1");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([limit as i64], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    pub fn list_all(&self) -> AppResult<Vec<RequestLogEntry>> {
        self.list_filtered(None, None, None)
    }

    /// 按 RFC3339 时间戳与 Provider 筛选请求日志；各参数为空表示不限制。
    pub fn list_filtered(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
    ) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!(
            "{LOG_SELECT} WHERE (?1 IS NULL OR timestamp >= ?1) AND (?2 IS NULL OR timestamp <= ?2) AND (?3 IS NULL OR provider_id = ?3) ORDER BY timestamp DESC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![start, end, provider_id], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    pub fn get(&self, id: &str) -> AppResult<Option<RequestLogEntry>> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!("{LOG_SELECT} WHERE id = ?1");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map([id], row_to_entry)?;
        Ok(rows.next().transpose()?)
    }

    pub fn get_detail(&self, id: &str) -> AppResult<Option<RequestLogDetailPayload>> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare("SELECT detail_json FROM request_log_details WHERE log_id = ?1")?;
        let mut rows = stmt.query_map([id], |row| row.get::<_, String>(0))?;
        let Some(raw) = rows.next().transpose()? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&raw)?))
    }

    pub fn list_by_conversation(
        &self,
        conversation_key: &str,
        exclude_id: &str,
        limit: usize,
    ) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!(
            "{LOG_SELECT} WHERE conversation_key = ?1 AND id != ?2 ORDER BY timestamp ASC LIMIT ?3"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![conversation_key, exclude_id, limit as i64], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    fn trim(conn: &Connection, max: usize) -> AppResult<()> {
        conn.execute(
            "
            DELETE FROM request_logs
            WHERE id IN (
                SELECT id FROM request_logs
                ORDER BY timestamp ASC
                LIMIT MAX(0, (SELECT COUNT(*) FROM request_logs) - ?1)
            )
            ",
            [max as i64],
        )?;
        Ok(())
    }
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }

    let add_column = |sql: &str| {
        if let Err(err) = conn.execute(sql, []) {
            let message = err.to_string();
            if !message.contains("duplicate column") {
                return Err(AppError::Database(err));
            }
        }
        Ok(())
    };

    add_column("ALTER TABLE request_logs ADD COLUMN conversation_key TEXT")?;
    add_column("ALTER TABLE request_logs ADD COLUMN message_count INTEGER NOT NULL DEFAULT 0")?;
    add_column("ALTER TABLE request_logs ADD COLUMN turn_number INTEGER NOT NULL DEFAULT 0")?;
    add_column("ALTER TABLE request_logs ADD COLUMN is_multi_turn INTEGER NOT NULL DEFAULT 0")?;
    add_column("ALTER TABLE request_logs ADD COLUMN cache_read_tokens INTEGER")?;
    add_column("ALTER TABLE request_logs ADD COLUMN cache_write_tokens INTEGER")?;
    add_column("ALTER TABLE request_logs ADD COLUMN estimated_cost_usd REAL")?;
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS request_log_details (
            log_id TEXT PRIMARY KEY,
            detail_json TEXT NOT NULL,
            FOREIGN KEY (log_id) REFERENCES request_logs(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS idx_request_logs_conversation_key
            ON request_logs(conversation_key);
        ",
    )?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<RequestLogEntry> {
    Ok(RequestLogEntry {
        id: row.get(0)?,
        timestamp: row.get(1)?,
        method: row.get(2)?,
        path: row.get(3)?,
        client: row.get(4)?,
        workspace: row.get(5)?,
        profile_id: row.get(6)?,
        provider_id: row.get(7)?,
        model: row.get(8)?,
        status: row.get::<_, i64>(9)? as u16,
        latency_ms: row.get::<_, i64>(10)? as u64,
        error: row.get(11)?,
        input_tokens: row.get(12)?,
        output_tokens: row.get(13)?,
        total_tokens: row.get(14)?,
        cache_read_tokens: row.get(15)?,
        cache_write_tokens: row.get(16)?,
        estimated_cost_usd: row.get(17)?,
        conversation_key: row.get(18)?,
        message_count: row.get::<_, i64>(19)? as u32,
        turn_number: row.get::<_, i64>(20)? as u32,
        is_multi_turn: row.get::<_, i64>(21)? != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ConversationAnalysis, LogContentNode};

    fn sample_entry(id: &str, timestamp: &str) -> RequestLogEntry {
        RequestLogEntry {
            id: id.into(),
            timestamp: timestamp.into(),
            method: "POST".into(),
            path: "/v1/chat/completions".into(),
            client: Some("codex".into()),
            workspace: None,
            profile_id: None,
            provider_id: Some("p1".into()),
            model: Some("gpt-4o".into()),
            status: 200,
            latency_ms: 42,
            error: None,
            input_tokens: Some(10),
            output_tokens: Some(5),
            total_tokens: Some(15),
            cache_read_tokens: None,
            cache_write_tokens: None,
            estimated_cost_usd: None,
            conversation_key: Some("conv-1".into()),
            message_count: 2,
            turn_number: 1,
            is_multi_turn: true,
        }
    }

    fn sample_detail() -> RequestLogDetailPayload {
        RequestLogDetailPayload {
            request_messages: vec![LogContentNode {
                role: Some("user".into()),
                kind: "message".into(),
                label: None,
                text: Some("hello".into()),
                children: vec![],
            }],
            response: None,
            analysis: ConversationAnalysis {
                conversation_key: Some("conv-1".into()),
                message_count: 1,
                turn_number: 1,
                is_multi_turn: false,
                has_system: false,
                has_tool_use: false,
            },
        }
    }

    #[test]
    fn list_filtered_by_timestamp_range() {
        let dir = std::env::temp_dir().join(format!("code-flow-log-filter-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        store
            .append(
                &sample_entry("early", "2026-05-20T08:00:00Z"),
                &detail,
            )
            .unwrap();
        store
            .append(
                &sample_entry("mid", "2026-05-22T12:00:00Z"),
                &detail,
            )
            .unwrap();
        store
            .append(
                &sample_entry("late", "2026-05-25T18:00:00Z"),
                &detail,
            )
            .unwrap();

        let filtered = store
            .list_filtered(
                Some("2026-05-21T00:00:00Z"),
                Some("2026-05-24T23:59:59Z"),
                None,
            )
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "mid");

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn list_filtered_by_provider_id() {
        let dir = std::env::temp_dir().join(format!("code-flow-log-provider-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut openai = sample_entry("openai-req", "2026-05-22T12:00:00Z");
        openai.provider_id = Some("openai".into());
        let mut anthropic = sample_entry("anthropic-req", "2026-05-22T13:00:00Z");
        anthropic.provider_id = Some("anthropic".into());

        store.append(&openai, &detail).unwrap();
        store.append(&anthropic, &detail).unwrap();

        let filtered = store.list_filtered(None, None, Some("openai")).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "openai-req");

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn append_list_detail_and_trim() {
        let dir = std::env::temp_dir().join(format!("code-flow-log-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");
        let store = LogStore::open(&db_path).unwrap();
        let detail = sample_detail();

        for i in 0..3 {
            store
                .append(
                    &sample_entry(
                        &format!("log-{i}"),
                        &format!("2026-05-25T10:0{i}:00Z"),
                    ),
                    &detail,
                )
                .unwrap();
        }

        let logs = store.list(2).unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].id, "log-2");
        assert!(logs[0].is_multi_turn);

        let saved = store.get_detail("log-2").unwrap().expect("detail");
        assert_eq!(saved.request_messages[0].text.as_deref(), Some("hello"));

        std::fs::remove_dir_all(dir).ok();
    }
}
