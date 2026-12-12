//! 远端 API 客户端（写穿模式）：
//! 所有写操作先推服务器（成功后服务器返回最新视图，由 commands 层覆盖本地缓存），
//! 失败即报错——断网诚实降级为只读；读操作走本地缓存。

use serde_json::{json, Value};

const DEFAULT_SERVER: &str = "http://119.91.203.134:8540";

#[derive(Clone)]
pub struct ApiClient {
    pub base: String,
    pub token: String,
}

impl ApiClient {
    pub fn from_settings(db: &db::Db) -> Self {
        let base = db
            .get_setting("server_url")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_SERVER.to_string());
        let token = db.get_setting("server_token").unwrap_or_default();
        ApiClient { base, token }
    }

    fn send(&self, method: &str, path: &str, body: Option<Value>) -> Result<Vec<u8>, String> {
        let url = format!("{}{}", self.base, path);
        let mut req = ureq::request(method, &url)
            .timeout(std::time::Duration::from_secs(8))
            .set("Authorization", &format!("Bearer {}", self.token));
        let resp = if let Some(b) = &body {
            let bytes = serde_json::to_vec(b).map_err(|e| e.to_string())?;
            req = req.set("Content-Type", "application/json");
            req.send_bytes(&bytes)
        } else {
            req.call()
        };
        match resp {
            Ok(r) => {
                let mut bytes = Vec::new();
                use std::io::Read;
                r.into_reader()
                    .read_to_end(&mut bytes)
                    .map_err(|e| format!("读取响应失败: {e}"))?;
                Ok(bytes)
            }
            Err(ureq::Error::Status(code, r)) => {
                let msg = r.into_string().unwrap_or_default();
                Err(format!("服务器返回 {code}: {msg}"))
            }
            Err(other) => Err(format!("服务器不可达（{other}）")),
        }
    }

    fn req(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        let bytes = self.send(method, path, body)?;
        serde_json::from_slice(&bytes).map_err(|e| format!("响应解析失败: {e}"))
    }

    pub fn ping(&self) -> Result<(), String> {
        self.req("GET", "/api/ping", None).map(|_| ())
    }

    /// 全量同步：拉取视图（commands 层负责写入缓存并向前端广播）
    pub fn fetch_view(&self) -> Result<Value, String> {
        self.req("GET", "/api/view", None)
    }

    pub fn create_task(&self, args: &Value) -> Result<Value, String> {
        self.req("POST", "/api/tasks", Some(args.clone()))
    }
    pub fn update_task(&self, id: i64, args: &Value) -> Result<Value, String> {
        self.req("PUT", &format!("/api/tasks/{id}"), Some(args.clone()))
    }
    pub fn delete_task(&self, id: i64) -> Result<Value, String> {
        self.req("DELETE", &format!("/api/tasks/{id}"), None)
    }
    pub fn toggle_complete(&self, id: i64, done: bool) -> Result<Value, String> {
        self.req(
            "POST",
            &format!("/api/tasks/{id}/complete"),
            Some(json!({ "done": done })),
        )
    }
    pub fn postpone(&self, id: i64) -> Result<Value, String> {
        self.req("POST", &format!("/api/tasks/{id}/postpone"), None)
    }
    pub fn reschedule(&self, id: i64, deadline: &str) -> Result<Value, String> {
        self.req(
            "POST",
            &format!("/api/tasks/{id}/reschedule"),
            Some(json!({ "deadline": deadline })),
        )
    }
    pub fn add_log(&self, id: i64, note: Option<&str>) -> Result<Value, String> {
        self.req(
            "POST",
            &format!("/api/tasks/{id}/log"),
            Some(json!({ "note": note })),
        )
    }
    pub fn log_entries(&self, id: i64) -> Result<Value, String> {
        self.req("GET", &format!("/api/tasks/{id}/logs"), None)
    }
    pub fn clear_done(&self) -> Result<Value, String> {
        self.req("POST", "/api/done/clear", None)
    }
}

use crate::db;
