use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

use crate::error::{AppError, AppResult};
use crate::models::{
    ClientSessionRecord, ConversationRecord, CostRecalcPreviewItem, ProviderLatencyStat,
    RequestLogDetailPayload, RequestLogEntry, SessionComposition, SessionFailureCluster,
    SessionModelCost, SessionTurnStat, UsageFact,
};

#[derive(Debug, Clone, serde::Serialize)]
pub struct DbSizeBreakdown {
    pub total: u64,
    pub request_logs_bytes: u64,
    pub detail_json_bytes: u64,
    pub log_count: i64,
    /// 主库空闲页字节数。删除或原地压缩后这些页仍留在文件里，VACUUM 后归还。
    pub freelist_bytes: u64,
    /// WAL 文件字节数。checkpoint 后归还。
    pub wal_bytes: u64,
}

const SCHEMA_VERSION: i32 = 13;

const LOG_SELECT: &str = "
    SELECT
        id, timestamp, method, path, client, workspace,
        profile_id, provider_id, model, requested_model, status, latency_ms,
        error, outcome, error_detail_json,
        input_tokens, output_tokens, total_tokens,
        cache_read_tokens, cache_write_tokens, estimated_cost_usd,
        conversation_key, client_session_id, thread_id,
        message_count, turn_number, is_multi_turn,
        upstream_connect_ms, ttft_ms,
        EXISTS(SELECT 1 FROM request_log_details d WHERE d.log_id = request_logs.id) AS detail_present
    FROM request_logs
";

#[derive(Clone)]
pub struct LogStore {
    conn: Arc<Mutex<Connection>>,
    db_path: std::path::PathBuf,
}

impl LogStore {
    pub fn open(db_path: impl AsRef<Path>) -> AppResult<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(&path)?;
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
            conn: Arc::new(Mutex::new(conn)),
            db_path: path,
        })
    }

    /// 返回数据库文件总大小（含 WAL），单位字节。
    pub fn db_size(&self) -> u64 {
        self.main_file_size() + self.wal_file_size()
    }

    fn main_file_size(&self) -> u64 {
        std::fs::metadata(&self.db_path)
            .map(|m| m.len())
            .unwrap_or(0)
    }

    fn wal_file_size(&self) -> u64 {
        let wal_path = self.db_path.with_extension("db-wal");
        std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0)
    }

    /// 返回数据库各部分大小分布。
    pub fn db_size_breakdown(&self) -> AppResult<DbSizeBreakdown> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let total = self.db_size();

        let detail_json_bytes: u64 = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(detail_json)), 0) FROM request_log_details",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as u64;

        let request_logs_bytes: u64 = conn
            .query_row(
                "SELECT COALESCE(SUM(
                    LENGTH(id) + LENGTH(timestamp) + LENGTH(method) + LENGTH(path)
                    + COALESCE(LENGTH(client), 0) + COALESCE(LENGTH(workspace), 0)
                    + COALESCE(LENGTH(profile_id), 0) + COALESCE(LENGTH(provider_id), 0)
                    + COALESCE(LENGTH(model), 0) + COALESCE(LENGTH(error), 0)
                    + COALESCE(LENGTH(conversation_key), 0) + COALESCE(LENGTH(client_session_id), 0)
                    + COALESCE(LENGTH(thread_id), 0)
                ), 0) FROM request_logs",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as u64;

        let log_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM request_logs", [], |row| row.get(0))
            .unwrap_or(0);

        let page_size: i64 = conn
            .query_row("PRAGMA page_size", [], |row| row.get(0))
            .unwrap_or(0);
        let freelist_count: i64 = conn
            .query_row("PRAGMA freelist_count", [], |row| row.get(0))
            .unwrap_or(0);
        let freelist_bytes = (page_size.max(0) as u64).saturating_mul(freelist_count.max(0) as u64);

        Ok(DbSizeBreakdown {
            total,
            request_logs_bytes,
            detail_json_bytes,
            log_count,
            freelist_bytes,
            wal_bytes: self.wal_file_size(),
        })
    }

    pub fn append(
        &self,
        entry: &RequestLogEntry,
        detail: &RequestLogDetailPayload,
        compress: bool,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "
            INSERT INTO request_logs (
                id, timestamp, method, path, client, workspace,
                profile_id, provider_id, model, requested_model, status, latency_ms,
                error, outcome, error_detail_json,
                input_tokens, output_tokens, total_tokens,
                cache_read_tokens, cache_write_tokens, estimated_cost_usd,
                conversation_key, client_session_id, thread_id,
                message_count, turn_number, is_multi_turn,
                upstream_connect_ms, ttft_ms
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29)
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
                entry.requested_model,
                entry.status,
                entry.latency_ms,
                entry.error,
                outcome_to_str(entry.outcome),
                error_detail_json(entry.error_detail.as_ref())?,
                entry.input_tokens,
                entry.output_tokens,
                entry.total_tokens,
                entry.cache_read_tokens,
                entry.cache_write_tokens,
                entry.estimated_cost_usd,
                entry.conversation_key,
                entry.client_session_id,
                entry.thread_id,
                entry.message_count,
                entry.turn_number,
                entry.is_multi_turn as i64,
                entry.upstream_connect_ms,
                entry.ttft_ms,
            ],
        )?;
        let detail_json = serde_json::to_vec(detail)?;
        let stored = if compress {
            zstd::encode_all(detail_json.as_slice(), 3)?
        } else {
            detail_json
        };
        tx.execute(
            "INSERT INTO request_log_details (log_id, detail_json) VALUES (?1, ?2)",
            params![entry.id, stored],
        )?;
        tx.commit()?;
        Self::upsert_client_session(&conn, entry)?;
        let summary = crate::gateway::log_capture::first_user_summary(detail, 120);
        Self::upsert_conversation(&conn, entry, summary)?;
        Ok(())
    }

    fn upsert_client_session(conn: &Connection, entry: &RequestLogEntry) -> AppResult<()> {
        let Some(session_id) = entry
            .client_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(());
        };

        let input = entry.input_tokens.unwrap_or(0) as i64;
        let output = entry.output_tokens.unwrap_or(0) as i64;
        let cache_read = entry.cache_read_tokens.unwrap_or(0) as i64;
        let cache_write = entry.cache_write_tokens.unwrap_or(0) as i64;
        let total = entry.total_tokens.unwrap_or(input as u64 + output as u64) as i64;
        let cost = entry.estimated_cost_usd.unwrap_or(0.0);

        conn.execute(
            "
            INSERT INTO client_sessions (
                session_id, client, workspace, profile_id, provider_id,
                started_at, last_seen_at,
                request_count, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                total_tokens, estimated_cost_usd, last_model, last_input_tokens
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 1, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            ON CONFLICT(session_id) DO UPDATE SET
                client = COALESCE(excluded.client, client_sessions.client),
                workspace = CASE
                    WHEN excluded.last_seen_at >= client_sessions.last_seen_at
                    THEN COALESCE(excluded.workspace, client_sessions.workspace)
                    ELSE client_sessions.workspace
                END,
                profile_id = CASE
                    WHEN excluded.last_seen_at >= client_sessions.last_seen_at
                    THEN COALESCE(excluded.profile_id, client_sessions.profile_id)
                    ELSE client_sessions.profile_id
                END,
                provider_id = CASE
                    WHEN excluded.last_seen_at >= client_sessions.last_seen_at
                    THEN COALESCE(excluded.provider_id, client_sessions.provider_id)
                    ELSE client_sessions.provider_id
                END,
                last_seen_at = CASE
                    WHEN excluded.last_seen_at >= client_sessions.last_seen_at
                    THEN excluded.last_seen_at
                    ELSE client_sessions.last_seen_at
                END,
                started_at = CASE
                    WHEN excluded.started_at < client_sessions.started_at
                    THEN excluded.started_at
                    ELSE client_sessions.started_at
                END,
                request_count = client_sessions.request_count + 1,
                input_tokens = client_sessions.input_tokens + excluded.input_tokens,
                output_tokens = client_sessions.output_tokens + excluded.output_tokens,
                cache_read_tokens = client_sessions.cache_read_tokens + excluded.cache_read_tokens,
                cache_write_tokens = client_sessions.cache_write_tokens + excluded.cache_write_tokens,
                total_tokens = client_sessions.total_tokens + excluded.total_tokens,
                estimated_cost_usd = client_sessions.estimated_cost_usd + excluded.estimated_cost_usd,
                last_model = CASE
                    WHEN excluded.last_seen_at >= client_sessions.last_seen_at
                    THEN COALESCE(excluded.last_model, client_sessions.last_model)
                    ELSE client_sessions.last_model
                END,
                last_input_tokens = CASE
                    WHEN excluded.last_seen_at >= client_sessions.last_seen_at
                    THEN excluded.last_input_tokens
                    ELSE client_sessions.last_input_tokens
                END
            ",
            params![
                session_id,
                entry.client,
                entry.workspace,
                entry.profile_id,
                entry.provider_id,
                entry.timestamp,
                input,
                output,
                cache_read,
                cache_write,
                total,
                cost,
                entry.model,
                entry.input_tokens.unwrap_or(0) as i64,
            ],
        )?;

        if let Some(conversation_key) = entry
            .conversation_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            conn.execute(
                "
                INSERT OR IGNORE INTO client_session_conversations (session_id, conversation_key)
                VALUES (?1, ?2)
                ",
                params![session_id, conversation_key],
            )?;
            conn.execute(
                "
                UPDATE client_sessions
                SET conversation_count = (
                    SELECT COUNT(*) FROM client_session_conversations
                    WHERE session_id = ?1
                )
                WHERE session_id = ?1
                ",
                [session_id],
            )?;
        }

        Ok(())
    }

    fn upsert_conversation(
        conn: &Connection,
        entry: &RequestLogEntry,
        summary: Option<String>,
    ) -> AppResult<()> {
        let Some(conversation_key) = entry
            .conversation_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(());
        };

        let input = entry.input_tokens.unwrap_or(0) as i64;
        let output = entry.output_tokens.unwrap_or(0) as i64;
        let cache_read = entry.cache_read_tokens.unwrap_or(0) as i64;
        let cache_write = entry.cache_write_tokens.unwrap_or(0) as i64;
        let total = entry.total_tokens.unwrap_or(input as u64 + output as u64) as i64;
        let cost = entry.estimated_cost_usd.unwrap_or(0.0);
        let turn_num = entry.turn_number as i64;

        conn.execute(
            "
            INSERT INTO conversations (
                conversation_key, client, workspace, profile_id, provider_id,
                client_session_id, thread_id,
                started_at, last_seen_at,
                request_count, turn_count, input_tokens, output_tokens,
                cache_read_tokens, cache_write_tokens,
                total_tokens, estimated_cost_usd,
                summary, last_model, last_input_tokens
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, 1, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
            ON CONFLICT(conversation_key) DO UPDATE SET
                client = COALESCE(excluded.client, conversations.client),
                workspace = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN COALESCE(excluded.workspace, conversations.workspace)
                    ELSE conversations.workspace
                END,
                profile_id = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN COALESCE(excluded.profile_id, conversations.profile_id)
                    ELSE conversations.profile_id
                END,
                provider_id = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN COALESCE(excluded.provider_id, conversations.provider_id)
                    ELSE conversations.provider_id
                END,
                client_session_id = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN COALESCE(excluded.client_session_id, conversations.client_session_id)
                    ELSE conversations.client_session_id
                END,
                thread_id = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN COALESCE(excluded.thread_id, conversations.thread_id)
                    ELSE conversations.thread_id
                END,
                last_seen_at = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN excluded.last_seen_at
                    ELSE conversations.last_seen_at
                END,
                started_at = CASE
                    WHEN excluded.started_at < conversations.started_at
                    THEN excluded.started_at
                    ELSE conversations.started_at
                END,
                request_count = conversations.request_count + 1,
                turn_count = MAX(conversations.turn_count, excluded.turn_count),
                input_tokens = conversations.input_tokens + excluded.input_tokens,
                output_tokens = conversations.output_tokens + excluded.output_tokens,
                cache_read_tokens = conversations.cache_read_tokens + excluded.cache_read_tokens,
                cache_write_tokens = conversations.cache_write_tokens + excluded.cache_write_tokens,
                total_tokens = conversations.total_tokens + excluded.total_tokens,
                estimated_cost_usd = conversations.estimated_cost_usd + excluded.estimated_cost_usd,
                summary = CASE
                    WHEN conversations.summary IS NULL OR conversations.summary = ''
                    THEN COALESCE(excluded.summary, conversations.summary)
                    ELSE conversations.summary
                END,
                last_model = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN COALESCE(excluded.last_model, conversations.last_model)
                    ELSE conversations.last_model
                END,
                last_input_tokens = CASE
                    WHEN excluded.last_seen_at >= conversations.last_seen_at
                    THEN excluded.last_input_tokens
                    ELSE conversations.last_input_tokens
                END
            ",
            params![
                conversation_key,
                entry.client,
                entry.workspace,
                entry.profile_id,
                entry.provider_id,
                entry.client_session_id,
                entry.thread_id,
                entry.timestamp,
                turn_num,
                input,
                output,
                cache_read,
                cache_write,
                total,
                cost,
                summary,
                entry.model,
                input,
            ],
        )?;

        Ok(())
    }

    /// 返回按 (provider_id, model) 分组的记录数，用于重算前预览。
    pub fn recalculate_preview(&self) -> AppResult<Vec<CostRecalcPreviewItem>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare(
            "SELECT COALESCE(provider_id, 'unknown'), COALESCE(model, 'unknown'), COUNT(*)
             FROM request_logs WHERE input_tokens IS NOT NULL
             GROUP BY provider_id, model ORDER BY COUNT(*) DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(CostRecalcPreviewItem {
                provider_id: row.get(0)?,
                provider_name: String::new(),
                model: row.get(1)?,
                record_count: row.get::<_, i64>(2)? as u64,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    pub fn recalculate_all_costs(
        &self,
        providers: &[crate::models::Provider],
        registry: &crate::models::ModelRegistry,
    ) -> AppResult<u64> {
        let mut entries = self.list_filtered(None, None, None)?;
        let mut updated = 0u64;

        for entry in &mut entries {
            let new_cost = crate::pricing::estimate_for_log(entry, providers, registry);
            if entry.estimated_cost_usd != new_cost {
                entry.estimated_cost_usd = new_cost;
                updated += 1;
            }
        }

        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let tx = conn.unchecked_transaction()?;

        for entry in &entries {
            tx.execute(
                "UPDATE request_logs SET estimated_cost_usd = ?1 WHERE id = ?2",
                params![entry.estimated_cost_usd, entry.id],
            )?;
        }

        let mut preserved_summaries = std::collections::HashMap::<String, Option<String>>::new();
        {
            let mut stmt = tx.prepare(
                "SELECT conversation_key, summary FROM conversations WHERE summary IS NOT NULL AND summary != ''",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            for row in rows {
                let (key, summary) = row?;
                preserved_summaries.insert(key, summary);
            }
        }

        tx.execute_batch(
            "
            DELETE FROM client_session_conversations;
            DELETE FROM client_sessions;
            DELETE FROM conversations;
            ",
        )?;

        for entry in &entries {
            Self::upsert_client_session(&tx, entry)?;
            let summary = entry
                .conversation_key
                .as_ref()
                .and_then(|key| preserved_summaries.get(key).cloned())
                .flatten();
            Self::upsert_conversation(&tx, entry, summary)?;
        }

        tx.commit()?;
        Ok(updated)
    }

    pub fn query_workspace(&self, query: &crate::models::RequestLogQuery) -> AppResult<crate::models::PagedRequestLogs> {
        let conn = self.conn.lock().map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let filter = "(?1 IS NULL OR instr(lower(COALESCE(model,'') || ' ' || id || ' ' || path || ' ' || COALESCE(workspace,'') || ' ' || COALESCE(conversation_key,'')), lower(?1)) > 0)
            AND (?2 IS NULL OR provider_id = ?2) AND (?3 IS NULL OR client = ?3)
            AND (?4 IS NULL OR (?4 = 'ok' AND outcome = 'ok' AND status < 400) OR (?4 = 'failed' AND (outcome != 'ok' OR status >= 400)))
            AND (?5 IS NULL OR timestamp >= ?5) AND (?6 IS NULL OR timestamp <= ?6)
            AND (?7 IS NULL OR client_session_id = ?7 OR thread_id = ?7)
            AND (?8 IS NULL OR conversation_key = ?8) AND (?9 IS NULL OR id = ?9)";
        let group_key = "CASE WHEN conversation_key IS NULL THEN 'request:' || id ELSE 'conversation:' || conversation_key END";
        let grouping = if query.grouped { format!(" GROUP BY {group_key}") } else { String::new() };
        let count_sql = format!("SELECT COUNT(*) FROM (SELECT 1 FROM request_logs WHERE {filter}{grouping})");
        let total = conn.query_row(&count_sql, params![query.search, query.provider_id, query.client, query.outcome, query.start, query.end, query.client_session_id, query.conversation_key, query.request_id], |row| row.get(0))?;
        let sql = if query.grouped {
            format!("{LOG_SELECT} WHERE {filter} AND {group_key} IN (SELECT {group_key} FROM request_logs WHERE {filter} GROUP BY {group_key} ORDER BY MAX(timestamp) DESC, {group_key} LIMIT ?10 OFFSET ?11) ORDER BY timestamp DESC, id DESC")
        } else {
            format!("{LOG_SELECT} WHERE {filter} ORDER BY timestamp DESC, id DESC LIMIT ?10 OFFSET ?11")
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![query.search, query.provider_id, query.client, query.outcome, query.start, query.end, query.client_session_id, query.conversation_key, query.request_id, query.limit.unwrap_or(20).clamp(1, 200) as i64, query.offset.unwrap_or(0) as i64], row_to_entry)?;
        let data = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(crate::models::PagedRequestLogs { data, total })
    }

    pub fn list(&self, limit: usize, offset: usize) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!("{LOG_SELECT} ORDER BY timestamp DESC LIMIT ?1 OFFSET ?2");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit as i64, offset as i64], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    /// 最近的失败和部分成功。不包含成功请求，避免被正常流量挤出列表。
    pub fn list_failures(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!(
            "{LOG_SELECT}
             WHERE (outcome != 'ok' OR status >= 400)
               AND (?1 IS NULL OR timestamp >= ?1)
               AND (?2 IS NULL OR timestamp <= ?2)
               AND (?3 IS NULL OR provider_id = ?3)
             ORDER BY timestamp DESC
             LIMIT ?4"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![start, end, provider_id, limit as i64], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    pub fn count(&self) -> AppResult<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        conn.query_row("SELECT COUNT(*) FROM request_logs", [], |row| row.get(0))
            .map_err(AppError::from)
    }

    pub fn count_conversations(&self) -> AppResult<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        conn.query_row(
            "SELECT COUNT(*) FROM (SELECT 1 FROM request_logs GROUP BY COALESCE(conversation_key, id))",
            [],
            |row| row.get(0),
        )
        .map_err(AppError::from)
    }

    /// 按对话（conversation_key）分页，确保同一对话的所有条目在同一页内。
    /// 没有 conversation_key 的单条请求各自作为独立组。
    pub fn list_conversation_entries(
        &self,
        limit: usize,
        offset: usize,
    ) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!(
            "{LOG_SELECT} WHERE COALESCE(conversation_key, id) IN (\
                SELECT COALESCE(conversation_key, id) AS gid \
                FROM request_logs \
                GROUP BY gid \
                ORDER BY MAX(timestamp) DESC \
                LIMIT ?1 OFFSET ?2\
            ) ORDER BY timestamp DESC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit as i64, offset as i64], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    #[allow(dead_code)]
    pub fn count_filtered(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
    ) -> AppResult<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        conn.query_row(
            "SELECT COUNT(*) FROM request_logs WHERE (?1 IS NULL OR timestamp >= ?1) AND (?2 IS NULL OR timestamp <= ?2) AND (?3 IS NULL OR provider_id = ?3)",
            params![start, end, provider_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)
    }

    /// 删除 timestamp 早于 `before` 的请求详情，保留 `request_logs` 统计元数据。
    /// 返回删除的详情行数。
    pub fn archive_old_logs(&self, before: &str) -> AppResult<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let deleted = conn.execute(
            "
            DELETE FROM request_log_details
            WHERE log_id IN (
                SELECT id FROM request_logs WHERE timestamp < ?1
            )
            ",
            [before],
        )?;
        Ok(deleted)
    }

    /// 按 RFC3339 时间戳与 Provider 筛选请求日志；各参数为空表示不限制。
    pub fn list_filtered(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
    ) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!(
            "{LOG_SELECT} WHERE (?1 IS NULL OR timestamp >= ?1) AND (?2 IS NULL OR timestamp <= ?2) AND (?3 IS NULL OR provider_id = ?3) ORDER BY timestamp DESC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![start, end, provider_id], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    /// 用量聚合只读请求元数据列，不做时间排序。
    pub fn list_usage_facts(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
    ) -> AppResult<Vec<UsageFact>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare(
            "
            SELECT
                timestamp, provider_id, model, client, workspace,
                client_session_id, conversation_key, outcome,
                input_tokens, output_tokens, total_tokens,
                cache_read_tokens, cache_write_tokens, estimated_cost_usd,
                error_detail_json
            FROM request_logs
            WHERE (?1 IS NULL OR timestamp >= ?1)
              AND (?2 IS NULL OR timestamp <= ?2)
              AND (?3 IS NULL OR provider_id = ?3)
            ",
        )?;
        let rows = stmt.query_map(params![start, end, provider_id], row_to_usage_fact)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    /// 按 Provider 汇总连接/首包/总耗时，供控制台延迟卡片使用。
    pub fn provider_latency_stats(&self, start: &str) -> AppResult<Vec<ProviderLatencyStat>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare(
            "
            SELECT
                provider_id,
                COUNT(*),
                CAST(AVG(upstream_connect_ms) AS INTEGER),
                CAST(AVG(ttft_ms) AS INTEGER),
                CAST(AVG(latency_ms) AS INTEGER)
            FROM request_logs
            WHERE timestamp >= ?1 AND provider_id IS NOT NULL AND provider_id != ''
            GROUP BY provider_id
            ORDER BY COUNT(*) DESC
            ",
        )?;
        let rows = stmt.query_map([start], |row| {
            Ok(ProviderLatencyStat {
                provider_id: row.get(0)?,
                request_count: row.get::<_, i64>(1)? as u64,
                avg_connect_ms: row.get::<_, Option<i64>>(2)?.unwrap_or(0) as u64,
                avg_ttft_ms: row.get::<_, Option<i64>>(3)?.unwrap_or(0) as u64,
                avg_total_ms: row.get::<_, i64>(4)? as u64,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    /// 按 last_seen_at 与 Provider 筛选持久化 Client Session。
    pub fn list_client_sessions(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
    ) -> AppResult<Vec<ClientSessionRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare(
            "
            SELECT
                session_id, client, workspace, profile_id, provider_id,
                started_at, last_seen_at,
                request_count, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                total_tokens, estimated_cost_usd, conversation_count,
                last_model, last_input_tokens
            FROM client_sessions
            WHERE (?1 IS NULL OR last_seen_at >= ?1)
              AND (?2 IS NULL OR last_seen_at <= ?2)
              AND (?3 IS NULL OR provider_id = ?3)
            ORDER BY last_seen_at DESC
            ",
        )?;
        let rows = stmt.query_map(params![start, end, provider_id], |row| {
            Ok(ClientSessionRecord {
                session_id: row.get(0)?,
                client: row.get(1)?,
                workspace: row.get(2)?,
                profile_id: row.get(3)?,
                provider_id: row.get(4)?,
                started_at: row.get(5)?,
                last_seen_at: row.get(6)?,
                request_count: row.get::<_, i64>(7)? as u64,
                input_tokens: row.get::<_, i64>(8)? as u64,
                output_tokens: row.get::<_, i64>(9)? as u64,
                cache_read_tokens: row.get::<_, Option<i64>>(10)?.unwrap_or(0) as u64,
                cache_write_tokens: row.get::<_, Option<i64>>(11)?.unwrap_or(0) as u64,
                total_tokens: row.get::<_, i64>(12)? as u64,
                estimated_cost_usd: row.get(13)?,
                conversation_count: row.get::<_, i64>(14)? as u64,
                last_model: row.get(15)?,
                last_input_tokens: row.get::<_, Option<i64>>(16)?.unwrap_or(0) as u64,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    /// 按轮次、模型和失败聚合一个会话。只读统计列，不读详情。
    pub fn session_composition(&self, session_id: &str) -> AppResult<SessionComposition> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;

        let mut turn_stmt = conn.prepare(
            "
            SELECT
                turn_number,
                COUNT(*),
                COALESCE(SUM(estimated_cost_usd), 0),
                COALESCE(MAX(input_tokens), 0),
                COALESCE(SUM(output_tokens), 0),
                SUM(CASE WHEN outcome = 'failed' THEN 1 ELSE 0 END)
            FROM request_logs
            WHERE client_session_id = ?1
            GROUP BY turn_number
            ORDER BY turn_number
            ",
        )?;
        let turns = turn_stmt
            .query_map([session_id], |row| {
                Ok(SessionTurnStat {
                    turn_number: row.get::<_, i64>(0)? as u32,
                    request_count: row.get::<_, i64>(1)? as u64,
                    estimated_cost_usd: row.get(2)?,
                    max_input_tokens: row.get::<_, i64>(3)? as u64,
                    output_tokens: row.get::<_, i64>(4)? as u64,
                    failed_count: row.get::<_, i64>(5)? as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut model_stmt = conn.prepare(
            "
            SELECT
                COALESCE(NULLIF(TRIM(model), ''), '未标注'),
                COUNT(*),
                COALESCE(SUM(estimated_cost_usd), 0)
            FROM request_logs
            WHERE client_session_id = ?1
            GROUP BY 1
            ORDER BY 3 DESC, 2 DESC
            ",
        )?;
        let models = model_stmt
            .query_map([session_id], |row| {
                Ok(SessionModelCost {
                    model: row.get(0)?,
                    request_count: row.get::<_, i64>(1)? as u64,
                    estimated_cost_usd: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut failure_stmt = conn.prepare(
            "
            SELECT
                turn_number,
                status,
                COALESCE(NULLIF(TRIM(model), ''), '未标注'),
                COUNT(*),
                MIN(SUBSTR(COALESCE(error, ''), 1, 180))
            FROM request_logs
            WHERE client_session_id = ?1 AND outcome = 'failed'
            GROUP BY turn_number, status, 3
            ORDER BY turn_number, 4 DESC
            ",
        )?;
        let failures = failure_stmt
            .query_map([session_id], |row| {
                let sample: String = row.get(4)?;
                let sample = sample.trim();
                Ok(SessionFailureCluster {
                    turn_number: row.get::<_, i64>(0)? as u32,
                    status: row.get::<_, i64>(1)? as u16,
                    model: row.get(2)?,
                    count: row.get::<_, i64>(3)? as u64,
                    sample_error: if sample.is_empty() {
                        None
                    } else {
                        Some(sample.to_string())
                    },
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(SessionComposition {
            turns,
            models,
            failures,
        })
    }

    /// 一次查出多个 session 下的 conversations，按 session_id 分组。
    pub fn list_conversations_for_sessions(
        &self,
        session_ids: &[String],
    ) -> AppResult<std::collections::HashMap<String, Vec<ConversationRecord>>> {
        let mut grouped = std::collections::HashMap::<String, Vec<ConversationRecord>>::new();
        if session_ids.is_empty() {
            return Ok(grouped);
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let placeholders = session_ids
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "
            SELECT
                j.session_id,
                c.conversation_key, c.client, c.workspace, c.profile_id, c.provider_id,
                c.client_session_id, c.thread_id,
                c.started_at, c.last_seen_at,
                c.request_count, c.turn_count, c.input_tokens, c.output_tokens,
                c.cache_read_tokens, c.cache_write_tokens,
                c.total_tokens, c.estimated_cost_usd,
                c.summary, c.last_model, c.last_input_tokens
            FROM client_session_conversations j
            JOIN conversations c ON c.conversation_key = j.conversation_key
            WHERE j.session_id IN ({placeholders})
            ORDER BY c.last_seen_at DESC
            "
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(session_ids.iter()), |row| {
            let session_id: String = row.get(0)?;
            Ok((session_id, conversation_row_from(row, 1)?))
        })?;
        for row in rows {
            let (session_id, record) = row?;
            grouped.entry(session_id).or_default().push(record);
        }
        Ok(grouped)
    }

    pub fn earliest_log_for_conversation(
        &self,
        conversation_key: &str,
    ) -> AppResult<Option<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql =
            format!("{LOG_SELECT} WHERE conversation_key = ?1 ORDER BY timestamp ASC LIMIT 1");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map([conversation_key], row_to_entry)?;
        Ok(rows.next().transpose()?)
    }

    pub fn get(&self, id: &str) -> AppResult<Option<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!("{LOG_SELECT} WHERE id = ?1");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map([id], row_to_entry)?;
        Ok(rows.next().transpose()?)
    }

    pub fn get_detail(&self, id: &str) -> AppResult<Option<RequestLogDetailPayload>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare(
            "SELECT typeof(detail_json), detail_json FROM request_log_details WHERE log_id = ?1",
        )?;
        let mut rows = stmt.query_map([id], |row| {
            let col_type: String = row.get(0)?;
            if col_type == "text" {
                Ok(row.get::<_, String>(1)?.into_bytes())
            } else {
                row.get(1)
            }
        })?;
        let Some(raw) = rows.next().transpose()? else {
            return Ok(None);
        };
        let json_bytes = if raw.len() >= 4 && raw[..4] == [0x28, 0xB5, 0x2F, 0xFD] {
            zstd::decode_all(&raw[..])?
        } else {
            raw
        };
        Ok(Some(serde_json::from_slice(&json_bytes)?))
    }

    pub fn list_by_conversation(
        &self,
        conversation_key: &str,
        exclude_id: &str,
        limit: usize,
    ) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = format!(
            "{LOG_SELECT} WHERE conversation_key = ?1 AND id != ?2 ORDER BY timestamp ASC LIMIT ?3"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params![conversation_key, exclude_id, limit as i64],
            row_to_entry,
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    /// Return recent test probe logs (client = "provider-test"), ordered by timestamp DESC.
    pub fn latest_test_logs(&self) -> AppResult<Vec<RequestLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let sql = "
            SELECT
                id, timestamp, method, path, client, workspace,
                profile_id, provider_id, model, requested_model, status, latency_ms,
                error, outcome, error_detail_json,
                input_tokens, output_tokens, total_tokens,
                cache_read_tokens, cache_write_tokens, estimated_cost_usd,
                conversation_key, client_session_id, thread_id,
                message_count, turn_number, is_multi_turn,
                upstream_connect_ms, ttft_ms,
                EXISTS(SELECT 1 FROM request_log_details d WHERE d.log_id = ranked.id) AS detail_present
            FROM (
                SELECT *,
                       ROW_NUMBER() OVER (
                           PARTITION BY provider_id, COALESCE(model, '')
                           ORDER BY timestamp DESC
                       ) AS rn
                FROM request_logs
                WHERE client = 'provider-test'
            ) ranked
            WHERE rn = 1
            ORDER BY timestamp DESC
            LIMIT 200
        ";
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version >= SCHEMA_VERSION {
        // Ensure columns from a partially-applied migration exist.
        ensure_columns(conn)?;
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
    add_column("ALTER TABLE request_logs ADD COLUMN client_session_id TEXT")?;
    add_column("ALTER TABLE request_logs ADD COLUMN thread_id TEXT")?;
    add_column("ALTER TABLE request_logs ADD COLUMN upstream_connect_ms INTEGER")?;
    add_column("ALTER TABLE request_logs ADD COLUMN ttft_ms INTEGER")?;
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS request_log_details (
            log_id TEXT PRIMARY KEY,
            detail_json TEXT NOT NULL,
            FOREIGN KEY (log_id) REFERENCES request_logs(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS idx_request_logs_conversation_key
            ON request_logs(conversation_key);
        CREATE INDEX IF NOT EXISTS idx_request_logs_client_session_id
            ON request_logs(client_session_id);

        CREATE TABLE IF NOT EXISTS client_sessions (
            session_id TEXT PRIMARY KEY,
            client TEXT,
            workspace TEXT,
            profile_id TEXT,
            provider_id TEXT,
            started_at TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            request_count INTEGER NOT NULL DEFAULT 0,
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            total_tokens INTEGER NOT NULL DEFAULT 0,
            estimated_cost_usd REAL NOT NULL DEFAULT 0,
            conversation_count INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_client_sessions_last_seen
            ON client_sessions(last_seen_at DESC);

        CREATE TABLE IF NOT EXISTS client_session_conversations (
            session_id TEXT NOT NULL,
            conversation_key TEXT NOT NULL,
            PRIMARY KEY (session_id, conversation_key)
        );
        ",
    )?;
    add_column("ALTER TABLE client_sessions ADD COLUMN provider_id TEXT")?;
    add_column(
        "ALTER TABLE client_sessions ADD COLUMN cache_read_tokens INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column(
        "ALTER TABLE client_sessions ADD COLUMN cache_write_tokens INTEGER NOT NULL DEFAULT 0",
    )?;
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_client_sessions_provider
            ON client_sessions(provider_id);

        CREATE TABLE IF NOT EXISTS conversations (
            conversation_key TEXT PRIMARY KEY,
            client TEXT,
            workspace TEXT,
            profile_id TEXT,
            provider_id TEXT,
            client_session_id TEXT,
            thread_id TEXT,
            started_at TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            request_count INTEGER NOT NULL DEFAULT 0,
            turn_count INTEGER NOT NULL DEFAULT 0,
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            cache_read_tokens INTEGER NOT NULL DEFAULT 0,
            cache_write_tokens INTEGER NOT NULL DEFAULT 0,
            total_tokens INTEGER NOT NULL DEFAULT 0,
            estimated_cost_usd REAL NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_conversations_last_seen
            ON conversations(last_seen_at DESC);
        CREATE INDEX IF NOT EXISTS idx_conversations_provider
            ON conversations(provider_id);
        CREATE INDEX IF NOT EXISTS idx_conversations_client_session
            ON conversations(client_session_id);
        ",
    )?;
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_request_logs_provider_id
            ON request_logs(provider_id);
        ",
    )?;

    // v10: 清理临时目录路径
    conn.execute_batch(
        "
        UPDATE client_sessions SET workspace = NULL
        WHERE workspace IN ('/tmp', '/private/tmp')
           OR workspace LIKE '/tmp/%'
           OR workspace LIKE '/private/tmp/%'
           OR workspace LIKE '/private/var/folders/%/T'
           OR workspace LIKE '/var/tmp/%'
           OR workspace LIKE '%appdata/local/temp%';
        UPDATE request_logs SET workspace = NULL
        WHERE workspace IN ('/tmp', '/private/tmp')
           OR workspace LIKE '/tmp/%'
           OR workspace LIKE '/private/tmp/%'
           OR workspace LIKE '/private/var/folders/%/T'
           OR workspace LIKE '/var/tmp/%'
           OR workspace LIKE '%appdata/local/temp%';
        ",
    )?;

    // v12: 请求结果归因字段
    add_column("ALTER TABLE request_logs ADD COLUMN outcome TEXT NOT NULL DEFAULT 'ok'")?;
    add_column("ALTER TABLE request_logs ADD COLUMN error_detail_json TEXT")?;
    add_column("ALTER TABLE request_logs ADD COLUMN requested_model TEXT")?;

    // v13: 会话列表摘要与最近模型，避免按对话读详情
    add_column("ALTER TABLE conversations ADD COLUMN summary TEXT")?;
    add_column("ALTER TABLE conversations ADD COLUMN last_model TEXT")?;
    add_column(
        "ALTER TABLE conversations ADD COLUMN last_input_tokens INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column("ALTER TABLE client_sessions ADD COLUMN last_model TEXT")?;
    add_column(
        "ALTER TABLE client_sessions ADD COLUMN last_input_tokens INTEGER NOT NULL DEFAULT 0",
    )?;
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_request_logs_ts_provider
            ON request_logs(timestamp, provider_id);
        ",
    )?;

    ensure_columns(conn)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// Idempotently add columns that may be missing from a partially-applied migration.
fn ensure_columns(conn: &Connection) -> AppResult<()> {
    let has_column = |table: &str, col: &str| -> bool {
        conn.prepare(&format!("SELECT {col} FROM {table} LIMIT 0"))
            .is_ok()
    };

    let add_column = |sql: &str| {
        if let Err(err) = conn.execute(sql, []) {
            let message = err.to_string();
            if !message.contains("duplicate column") {
                return Err(AppError::Database(err));
            }
        }
        Ok(())
    };

    if !has_column("client_sessions", "cache_read_tokens") {
        add_column(
            "ALTER TABLE client_sessions ADD COLUMN cache_read_tokens INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    if !has_column("client_sessions", "cache_write_tokens") {
        add_column(
            "ALTER TABLE client_sessions ADD COLUMN cache_write_tokens INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    if !has_column("conversations", "turn_count") {
        add_column("ALTER TABLE conversations ADD COLUMN turn_count INTEGER NOT NULL DEFAULT 0")?;
    }
    if !has_column("conversations", "cache_read_tokens") {
        add_column(
            "ALTER TABLE conversations ADD COLUMN cache_read_tokens INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    if !has_column("conversations", "cache_write_tokens") {
        add_column(
            "ALTER TABLE conversations ADD COLUMN cache_write_tokens INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    if !has_column("request_logs", "upstream_connect_ms") {
        add_column("ALTER TABLE request_logs ADD COLUMN upstream_connect_ms INTEGER")?;
    }
    if !has_column("request_logs", "ttft_ms") {
        add_column("ALTER TABLE request_logs ADD COLUMN ttft_ms INTEGER")?;
    }
    if !has_column("request_logs", "requested_model") {
        add_column("ALTER TABLE request_logs ADD COLUMN requested_model TEXT")?;
    }
    if !has_column("request_logs", "outcome") {
        add_column("ALTER TABLE request_logs ADD COLUMN outcome TEXT NOT NULL DEFAULT 'ok'")?;
    }
    if !has_column("request_logs", "error_detail_json") {
        add_column("ALTER TABLE request_logs ADD COLUMN error_detail_json TEXT")?;
    }
    if !has_column("conversations", "summary") {
        add_column("ALTER TABLE conversations ADD COLUMN summary TEXT")?;
    }
    if !has_column("conversations", "last_model") {
        add_column("ALTER TABLE conversations ADD COLUMN last_model TEXT")?;
    }
    if !has_column("conversations", "last_input_tokens") {
        add_column(
            "ALTER TABLE conversations ADD COLUMN last_input_tokens INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    if !has_column("client_sessions", "last_model") {
        add_column("ALTER TABLE client_sessions ADD COLUMN last_model TEXT")?;
    }
    if !has_column("client_sessions", "last_input_tokens") {
        add_column(
            "ALTER TABLE client_sessions ADD COLUMN last_input_tokens INTEGER NOT NULL DEFAULT 0",
        )?;
    }

    // One-time recompute: fix total_tokens that was missing cache_read + cache_write
    conn.execute_batch(
        "
        UPDATE client_sessions SET total_tokens = (
            SELECT COALESCE(SUM(
                COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0)
                + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0)
            ), 0)
            FROM request_logs WHERE client_session_id = client_sessions.session_id
        )
        WHERE session_id IN (SELECT DISTINCT client_session_id FROM request_logs WHERE client_session_id IS NOT NULL);

        UPDATE conversations SET total_tokens = (
            SELECT COALESCE(SUM(
                COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0)
                + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0)
            ), 0)
            FROM request_logs WHERE conversation_key = conversations.conversation_key
        )
        WHERE conversation_key IN (SELECT DISTINCT conversation_key FROM request_logs WHERE conversation_key IS NOT NULL);
        ",
    )?;

    Ok(())
}

impl LogStore {
    /// 执行 VACUUM 回收已删除/压缩数据占用的物理空间。
    pub fn vacuum(&self) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        conn.execute_batch("VACUUM;")?;
        tracing::info!("database VACUUM completed");
        Ok(())
    }

    /// 压缩最多 `batch_size` 条未压缩的 detail_json 行，返回本次压缩的行数。
    pub fn compress_batch(&self, batch_size: usize) -> AppResult<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn.prepare(
            "SELECT log_id, typeof(detail_json), detail_json FROM request_log_details LIMIT ?1",
        )?;
        let rows: Vec<(String, Vec<u8>)> = stmt
            .query_map(params![batch_size as i64], |row| {
                let log_id: String = row.get(0)?;
                let col_type: String = row.get(1)?;
                let raw: Vec<u8> = if col_type == "text" {
                    row.get::<_, String>(2)?.into_bytes()
                } else {
                    row.get(2)?
                };
                Ok((log_id, raw))
            })?
            .collect::<Result<_, _>>()?;

        let mut count = 0usize;
        let mut update =
            conn.prepare("UPDATE request_log_details SET detail_json = ?1 WHERE log_id = ?2")?;
        for (log_id, raw) in &rows {
            if raw.len() >= 4 && raw[..4] == [0x28, 0xB5, 0x2F, 0xFD] {
                continue;
            }
            let compressed = zstd::encode_all(raw.as_slice(), 3)?;
            update.execute(params![compressed, log_id])?;
            count += 1;
        }

        if count > 0 {
            tracing::info!("compressed {count} detail rows with zstd (batch)");
        }
        Ok(count)
    }

    /// 压缩所有未压缩的 detail_json 行，返回压缩的行数。
    pub fn compress_all_uncompressed(&self) -> AppResult<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::Message("log db lock poisoned".into()))?;
        let mut stmt = conn
            .prepare("SELECT log_id, typeof(detail_json), detail_json FROM request_log_details")?;
        let rows: Vec<(String, Vec<u8>)> = stmt
            .query_map([], |row| {
                let log_id: String = row.get(0)?;
                let col_type: String = row.get(1)?;
                let raw: Vec<u8> = if col_type == "text" {
                    row.get::<_, String>(2)?.into_bytes()
                } else {
                    row.get(2)?
                };
                Ok((log_id, raw))
            })?
            .collect::<Result<_, _>>()?;

        if rows.is_empty() {
            return Ok(0);
        }

        let mut count = 0usize;
        let mut update =
            conn.prepare("UPDATE request_log_details SET detail_json = ?1 WHERE log_id = ?2")?;
        for (log_id, raw) in &rows {
            if raw.len() >= 4 && raw[..4] == [0x28, 0xB5, 0x2F, 0xFD] {
                continue;
            }
            let compressed = zstd::encode_all(raw.as_slice(), 3)?;
            update.execute(params![compressed, log_id])?;
            count += 1;
        }

        if count > 0 {
            tracing::info!("compressed {count} detail rows with zstd");
        }
        Ok(count)
    }
}

fn conversation_row_from(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> rusqlite::Result<ConversationRecord> {
    Ok(ConversationRecord {
        conversation_key: row.get(offset)?,
        client: row.get(offset + 1)?,
        workspace: row.get(offset + 2)?,
        profile_id: row.get(offset + 3)?,
        provider_id: row.get(offset + 4)?,
        client_session_id: row.get(offset + 5)?,
        thread_id: row.get(offset + 6)?,
        started_at: row.get(offset + 7)?,
        last_seen_at: row.get(offset + 8)?,
        request_count: row.get::<_, i64>(offset + 9)? as u64,
        turn_count: row.get::<_, i64>(offset + 10)? as u64,
        input_tokens: row.get::<_, i64>(offset + 11)? as u64,
        output_tokens: row.get::<_, i64>(offset + 12)? as u64,
        cache_read_tokens: row.get::<_, i64>(offset + 13)? as u64,
        cache_write_tokens: row.get::<_, i64>(offset + 14)? as u64,
        total_tokens: row.get::<_, i64>(offset + 15)? as u64,
        estimated_cost_usd: row.get(offset + 16)?,
        summary: row.get(offset + 17)?,
        last_model: row.get(offset + 18)?,
        last_input_tokens: row.get::<_, Option<i64>>(offset + 19)?.unwrap_or(0) as u64,
    })
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<RequestLogEntry> {
    let error_detail_json: Option<String> = row.get(14)?;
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
        requested_model: row.get(9)?,
        status: row.get::<_, i64>(10)? as u16,
        latency_ms: row.get::<_, i64>(11)? as u64,
        error: row.get(12)?,
        outcome: parse_outcome(row.get::<_, Option<String>>(13)?.as_deref()),
        error_detail: parse_error_detail(error_detail_json.as_deref()),
        input_tokens: row.get(15)?,
        output_tokens: row.get(16)?,
        total_tokens: row.get(17)?,
        cache_read_tokens: row.get(18)?,
        cache_write_tokens: row.get(19)?,
        estimated_cost_usd: row.get(20)?,
        conversation_key: row.get(21)?,
        client_session_id: row.get(22)?,
        thread_id: row.get(23)?,
        message_count: row.get::<_, i64>(24)? as u32,
        turn_number: row.get::<_, i64>(25)? as u32,
        is_multi_turn: row.get::<_, i64>(26)? != 0,
        upstream_connect_ms: row.get::<_, Option<i64>>(27)?.map(|v| v as u64),
        ttft_ms: row.get::<_, Option<i64>>(28)?.map(|v| v as u64),
        detail_present: row.get::<_, i64>(29)? != 0,
    })
}

fn outcome_to_str(outcome: crate::models::RequestOutcome) -> &'static str {
    match outcome {
        crate::models::RequestOutcome::Ok => "ok",
        crate::models::RequestOutcome::Partial => "partial",
        crate::models::RequestOutcome::Failed => "failed",
    }
}

fn parse_outcome(raw: Option<&str>) -> crate::models::RequestOutcome {
    match raw.unwrap_or("ok") {
        "partial" => crate::models::RequestOutcome::Partial,
        "failed" => crate::models::RequestOutcome::Failed,
        _ => crate::models::RequestOutcome::Ok,
    }
}

fn error_detail_json(
    detail: Option<&crate::models::RequestErrorDetail>,
) -> AppResult<Option<String>> {
    match detail {
        Some(d) => Ok(Some(serde_json::to_string(d)?)),
        None => Ok(None),
    }
}

fn parse_error_detail(raw: Option<&str>) -> Option<crate::models::RequestErrorDetail> {
    raw.and_then(|json| serde_json::from_str(json).ok())
}

fn row_to_usage_fact(row: &rusqlite::Row<'_>) -> rusqlite::Result<UsageFact> {
    let error_detail_json: Option<String> = row.get(14)?;
    Ok(UsageFact {
        timestamp: row.get(0)?,
        provider_id: row.get(1)?,
        model: row.get(2)?,
        client: row.get(3)?,
        workspace: row.get(4)?,
        client_session_id: row.get(5)?,
        conversation_key: row.get(6)?,
        outcome: parse_outcome(row.get::<_, Option<String>>(7)?.as_deref()),
        input_tokens: row.get(8)?,
        output_tokens: row.get(9)?,
        total_tokens: row.get(10)?,
        cache_read_tokens: row.get(11)?,
        cache_write_tokens: row.get(12)?,
        estimated_cost_usd: row.get(13)?,
        error_detail: parse_error_detail(error_detail_json.as_deref()),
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
            requested_model: None,
            status: 200,
            latency_ms: 42,
            error: None,
            outcome: crate::models::RequestOutcome::Ok,
            error_detail: None,
            input_tokens: Some(10),
            output_tokens: Some(5),
            total_tokens: Some(15),
            cache_read_tokens: None,
            cache_write_tokens: None,
            estimated_cost_usd: None,
            conversation_key: Some("conv-1".into()),
            client_session_id: None,
            thread_id: None,
            message_count: 2,
            turn_number: 1,
            is_multi_turn: true,
            upstream_connect_ms: None,
            ttft_ms: None,
            detail_present: true,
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
                debug_client_session_id: None,
            },
            request_headers: Vec::new(),
            request_body: None,
            response_headers: Vec::new(),
            response_body: None,
        }
    }

    #[test]
    fn workspace_query_filters_before_paging_and_keeps_group_counts() {
        use crate::models::RequestLogQuery;
        let dir = std::env::temp_dir().join(format!("prism-workspace-query-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("logs.db")).unwrap();
        for (i, (session, conversation, provider, failed)) in [
            ("session-a", "conversation-a", "p1", false),
            ("session-a", "conversation-a", "p1", true),
            ("session-b", "conversation-b", "p2", false),
            ("session-a", "conversation-c", "p1", true),
        ].into_iter().enumerate() {
            let mut entry = sample_entry(&format!("request-{i}"), &format!("2026-12-02T10:0{i}:00Z"));
            entry.client_session_id = Some(session.into());
            entry.conversation_key = Some(conversation.into());
            entry.provider_id = Some(provider.into());
            if failed { entry.status = 500; entry.outcome = crate::models::RequestOutcome::Failed; }
            store.append(&entry, &sample_detail(), false).unwrap();
        }
        let mut q = RequestLogQuery { client_session_id: Some("session-a".into()), limit: Some(1), ..Default::default() };
        let page = store.query_workspace(&q).unwrap();
        assert_eq!(page.total, 3);
        assert_eq!(page.data[0].id, "request-3");
        q.offset = Some(1);
        assert_eq!(store.query_workspace(&q).unwrap().data[0].id, "request-1");
        q.grouped = true;
        let group = store.query_workspace(&q).unwrap();
        assert_eq!(group.total, 2);
        assert_eq!(group.data.len(), 2);
        assert!(group.data.iter().all(|r| r.conversation_key.as_deref() == Some("conversation-a")));
        q.outcome = Some("failed".into());
        let failures = store.query_workspace(&q).unwrap();
        assert_eq!(failures.total, 2);
        assert_eq!(failures.data.len(), 1);
        assert_eq!(failures.data[0].status, 500);
        q.search = Some("%_".into());
        assert_eq!(store.query_workspace(&q).unwrap().total, 0);
        q = RequestLogQuery { request_id: Some("request-2".into()), ..Default::default() };
        assert_eq!(store.query_workspace(&q).unwrap().data[0].provider_id.as_deref(), Some("p2"));
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn list_filtered_by_timestamp_range() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-log-filter-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        store
            .append(
                &sample_entry("early", "2026-05-20T08:00:00Z"),
                &detail,
                false,
            )
            .unwrap();
        store
            .append(&sample_entry("mid", "2026-05-22T12:00:00Z"), &detail, false)
            .unwrap();
        store
            .append(
                &sample_entry("late", "2026-05-25T18:00:00Z"),
                &detail,
                false,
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
        let dir =
            std::env::temp_dir().join(format!("prism-flow-log-provider-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut openai = sample_entry("openai-req", "2026-05-22T12:00:00Z");
        openai.provider_id = Some("openai".into());
        let mut anthropic = sample_entry("anthropic-req", "2026-05-22T13:00:00Z");
        anthropic.provider_id = Some("anthropic".into());

        store.append(&openai, &detail, false).unwrap();
        store.append(&anthropic, &detail, false).unwrap();

        let filtered = store.list_filtered(None, None, Some("openai")).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "openai-req");

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn upserts_client_session_stats_on_append() {
        let dir = std::env::temp_dir().join(format!("prism-flow-session-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut first = sample_entry("sess-1", "2026-05-25T10:00:00Z");
        first.client_session_id = Some("sess-a".into());
        first.conversation_key = Some("conv-1".into());
        first.input_tokens = Some(10);
        first.output_tokens = Some(5);
        first.total_tokens = Some(15);
        store.append(&first, &detail, false).unwrap();

        let mut second = sample_entry("sess-2", "2026-05-25T11:00:00Z");
        second.client_session_id = Some("sess-a".into());
        second.conversation_key = Some("conv-2".into());
        second.input_tokens = Some(20);
        second.output_tokens = Some(10);
        second.total_tokens = Some(30);
        store.append(&second, &detail, false).unwrap();

        let conn = Connection::open(dir.join("test.db")).unwrap();
        let (request_count, total_tokens, conversation_count): (i64, i64, i64) = conn
            .query_row(
                "SELECT request_count, total_tokens, conversation_count FROM client_sessions WHERE session_id = ?1",
                ["sess-a"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(request_count, 2);
        assert_eq!(total_tokens, 45);
        assert_eq!(conversation_count, 2);

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn list_client_sessions_filters_by_last_seen_and_provider() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-session-list-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut openai_early = sample_entry("openai-early", "2026-05-20T08:00:00Z");
        openai_early.client_session_id = Some("sess-openai-old".into());
        openai_early.provider_id = Some("openai".into());

        let mut openai_recent = sample_entry("openai-recent", "2026-05-24T12:00:00Z");
        openai_recent.client_session_id = Some("sess-openai-new".into());
        openai_recent.provider_id = Some("openai".into());

        let mut anthropic = sample_entry("anthropic-recent", "2026-05-24T13:00:00Z");
        anthropic.client_session_id = Some("sess-anthropic".into());
        anthropic.provider_id = Some("anthropic".into());

        store.append(&openai_early, &detail, false).unwrap();
        store.append(&openai_recent, &detail, false).unwrap();
        store.append(&anthropic, &detail, false).unwrap();

        let filtered = store
            .list_client_sessions(
                Some("2026-05-22T00:00:00Z"),
                Some("2026-05-25T23:59:59Z"),
                Some("openai"),
            )
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].session_id, "sess-openai-new");
        assert_eq!(filtered[0].provider_id.as_deref(), Some("openai"));

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn upserts_conversation_stats_on_append() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-conversation-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut first = sample_entry("conv-1", "2026-05-25T10:00:00Z");
        first.conversation_key = Some("thread-a".into());
        first.client_session_id = Some("sess-a".into());
        first.thread_id = Some("thread-a".into());
        first.input_tokens = Some(10);
        first.output_tokens = Some(5);
        first.total_tokens = Some(15);
        store.append(&first, &detail, false).unwrap();

        let mut second = sample_entry("conv-2", "2026-05-25T11:00:00Z");
        second.conversation_key = Some("thread-a".into());
        second.client_session_id = Some("sess-a".into());
        second.thread_id = Some("thread-a".into());
        second.input_tokens = Some(20);
        second.output_tokens = Some(10);
        second.total_tokens = Some(30);
        store.append(&second, &detail, false).unwrap();

        let conn = Connection::open(dir.join("test.db")).unwrap();
        let (request_count, total_tokens, client_session_id): (i64, i64, Option<String>) = conn
            .query_row(
                "SELECT request_count, total_tokens, client_session_id FROM conversations WHERE conversation_key = ?1",
                ["thread-a"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(request_count, 2);
        assert_eq!(total_tokens, 45);
        assert_eq!(client_session_id.as_deref(), Some("sess-a"));

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn persists_conversation_summary_once_and_updates_last_model() {
        let dir = std::env::temp_dir().join(format!(
            "prism-flow-conversation-summary-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut first = sample_entry("turn-1", "2026-05-25T10:00:00Z");
        first.conversation_key = Some("conv-summary".into());
        first.client_session_id = Some("sess-summary".into());
        first.model = Some("claude-sonnet".into());
        first.input_tokens = Some(42);
        store.append(&first, &detail, false).unwrap();

        let mut later_detail = sample_detail();
        later_detail.request_messages[0].text = Some("second turn".into());
        let mut second = sample_entry("turn-2", "2026-05-25T11:00:00Z");
        second.conversation_key = Some("conv-summary".into());
        second.client_session_id = Some("sess-summary".into());
        second.model = Some("gpt-4o".into());
        second.input_tokens = Some(99);
        store.append(&second, &later_detail, false).unwrap();

        let grouped = store
            .list_conversations_for_sessions(&["sess-summary".into()])
            .unwrap();
        assert_eq!(grouped["sess-summary"].len(), 1);
        assert_eq!(grouped["sess-summary"][0].summary.as_deref(), Some("hello"));
        assert_eq!(grouped["sess-summary"][0].last_model.as_deref(), Some("gpt-4o"));
        assert_eq!(grouped["sess-summary"][0].last_input_tokens, 99);

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn list_usage_facts_does_not_require_sort() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-usage-facts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();
        store
            .append(&sample_entry("a", "2026-05-20T08:00:00Z"), &detail, false)
            .unwrap();
        store
            .append(&sample_entry("b", "2026-05-22T12:00:00Z"), &detail, false)
            .unwrap();

        let facts = store.list_usage_facts(None, None, None).unwrap();
        let logs = store.list_filtered(None, None, None).unwrap();
        assert_eq!(facts.len(), logs.len());
        assert_eq!(
            facts
                .iter()
                .map(|f| f.total_tokens.unwrap_or(0))
                .sum::<u64>(),
            logs.iter()
                .map(|l| l.total_tokens.unwrap_or(0))
                .sum::<u64>()
        );

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn migrates_v4_database_without_client_session_provider_id() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-migrate-v4-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "
                PRAGMA user_version = 4;
                CREATE TABLE request_logs (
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
                    is_multi_turn INTEGER NOT NULL DEFAULT 0,
                    cache_read_tokens INTEGER,
                    cache_write_tokens INTEGER,
                    estimated_cost_usd REAL,
                    client_session_id TEXT,
                    thread_id TEXT
                );
                CREATE TABLE client_sessions (
                    session_id TEXT PRIMARY KEY,
                    client TEXT,
                    workspace TEXT,
                    profile_id TEXT,
                    started_at TEXT NOT NULL,
                    last_seen_at TEXT NOT NULL,
                    request_count INTEGER NOT NULL DEFAULT 0,
                    input_tokens INTEGER NOT NULL DEFAULT 0,
                    output_tokens INTEGER NOT NULL DEFAULT 0,
                    total_tokens INTEGER NOT NULL DEFAULT 0,
                    estimated_cost_usd REAL NOT NULL DEFAULT 0,
                    conversation_count INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX idx_client_sessions_last_seen
                    ON client_sessions(last_seen_at DESC);
                CREATE TABLE client_session_conversations (
                    session_id TEXT NOT NULL,
                    conversation_key TEXT NOT NULL,
                    PRIMARY KEY (session_id, conversation_key)
                );
                ",
            )
            .unwrap();
        }

        let store = LogStore::open(&db_path).unwrap();
        let conn = Connection::open(&db_path).unwrap();
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);

        let provider_column: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('client_sessions') WHERE name = 'provider_id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(provider_column, 1);

        let conversations_table: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'conversations'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(conversations_table, 1);

        let _ = store.list_client_sessions(None, None, None).unwrap();

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn migrates_real_world_v4_database_copy() {
        let src = dirs::home_dir()
            .unwrap()
            .join("Library/Application Support/com.aiden.prism-flow/prism-flow.db");
        if !src.exists() {
            return;
        }

        let dir =
            std::env::temp_dir().join(format!("prism-flow-migrate-user-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");
        std::fs::copy(&src, &db_path).unwrap();

        let store = LogStore::open(&db_path).expect("user db copy should migrate");
        let _ = store.list(10, 0).expect("list logs");
        let _ = store
            .list_client_sessions(None, None, None)
            .expect("list sessions");

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn archive_removes_details_but_keeps_request_logs() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-log-archive-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        store
            .append(&sample_entry("old", "2026-05-10T08:00:00Z"), &detail, false)
            .unwrap();
        store
            .append(&sample_entry("new", "2026-05-25T12:00:00Z"), &detail, false)
            .unwrap();

        let deleted = store.archive_old_logs("2026-05-20T00:00:00Z").unwrap();
        assert_eq!(deleted, 1);

        let logs = store.list(10, 0).unwrap();
        assert_eq!(logs.len(), 2);

        let old = logs.iter().find(|l| l.id == "old").expect("old log");
        let new = logs.iter().find(|l| l.id == "new").expect("new log");
        assert!(!old.detail_present);
        assert!(new.detail_present);
        assert_eq!(old.total_tokens, Some(15));
        assert!(store.get_detail("old").unwrap().is_none());
        assert!(store.get_detail("new").unwrap().is_some());

        let usage_logs = store.list_filtered(None, None, None).unwrap();
        assert_eq!(usage_logs.len(), 2);
        assert_eq!(
            usage_logs
                .iter()
                .map(|l| l.total_tokens.unwrap_or(0))
                .sum::<u64>(),
            30
        );

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn append_list_detail_and_trim() {
        let dir =
            std::env::temp_dir().join(format!("prism-flow-log-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");
        let store = LogStore::open(&db_path).unwrap();
        let detail = sample_detail();

        for i in 0..3 {
            store
                .append(
                    &sample_entry(&format!("log-{i}"), &format!("2026-05-25T10:0{i}:00Z")),
                    &detail,
                    false,
                )
                .unwrap();
        }

        let logs = store.list(2, 0).unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].id, "log-2");
        assert!(logs[0].is_multi_turn);

        let saved = store.get_detail("log-2").unwrap().expect("detail");
        assert_eq!(saved.request_messages[0].text.as_deref(), Some("hello"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn session_composition_groups_turns_models_and_failures() {
        let dir = std::env::temp_dir().join(format!(
            "prism-flow-session-composition-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = LogStore::open(dir.join("test.db")).unwrap();
        let detail = sample_detail();

        let mut burst_ok = sample_entry("burst-ok", "2026-05-25T10:00:00Z");
        burst_ok.client_session_id = Some("sess-a".into());
        burst_ok.turn_number = 1;
        burst_ok.model = Some("opus".into());
        burst_ok.input_tokens = Some(80);
        burst_ok.output_tokens = Some(5);
        burst_ok.estimated_cost_usd = Some(1.0);

        let mut burst_fail = sample_entry("burst-fail", "2026-05-25T10:00:01Z");
        burst_fail.client_session_id = Some("sess-a".into());
        burst_fail.turn_number = 1;
        burst_fail.model = Some("opus".into());
        burst_fail.status = 429;
        burst_fail.outcome = crate::models::RequestOutcome::Failed;
        burst_fail.error = Some("rate limit".into());
        burst_fail.input_tokens = Some(100);
        burst_fail.output_tokens = Some(10);
        burst_fail.estimated_cost_usd = Some(0.5);

        let mut later = sample_entry("later", "2026-05-25T10:05:00Z");
        later.client_session_id = Some("sess-a".into());
        later.turn_number = 2;
        later.model = Some("sonnet".into());
        later.input_tokens = Some(200);
        later.output_tokens = Some(3);
        later.estimated_cost_usd = Some(2.0);

        store.append(&burst_ok, &detail, false).unwrap();
        store.append(&burst_fail, &detail, false).unwrap();
        store.append(&later, &detail, false).unwrap();

        let composition = store.session_composition("sess-a").unwrap();
        assert_eq!(composition.turns.len(), 2);
        assert_eq!(composition.turns[0].turn_number, 1);
        assert_eq!(composition.turns[0].request_count, 2);
        assert!((composition.turns[0].estimated_cost_usd - 1.5).abs() < 0.001);
        assert_eq!(composition.turns[0].max_input_tokens, 100);
        assert_eq!(composition.turns[0].output_tokens, 15);
        assert_eq!(composition.turns[0].failed_count, 1);
        assert_eq!(composition.turns[1].request_count, 1);
        assert_eq!(composition.turns[1].max_input_tokens, 200);

        assert_eq!(composition.models[0].model, "sonnet");
        assert_eq!(composition.models[1].model, "opus");
        assert_eq!(composition.models[1].request_count, 2);

        assert_eq!(composition.failures.len(), 1);
        assert_eq!(composition.failures[0].turn_number, 1);
        assert_eq!(composition.failures[0].status, 429);
        assert_eq!(composition.failures[0].count, 1);
        assert_eq!(
            composition.failures[0].sample_error.as_deref(),
            Some("rate limit")
        );

        std::fs::remove_dir_all(dir).ok();
    }
}
