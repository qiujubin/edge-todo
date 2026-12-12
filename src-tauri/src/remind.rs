//! 后台循环（30s）：从服务器拉取视图 → 覆盖本地缓存 → 广播前端；
//! 并基于视图中的到期信息做本地到期通知（提前 30 分钟，当日每任务一次）。

use std::collections::HashSet;
use std::sync::Arc;

use tauri::{AppHandle, Emitter};

use crate::db::Db;
use crate::remote::ApiClient;

pub fn spawn(app: tauri::AppHandle, db: Arc<std::sync::Mutex<Db>>) {
    std::thread::spawn(move || {
        let mut notified: HashSet<(i64, String)> = HashSet::new();
        let mut last_urgent: Option<bool> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            let remote = {
                let Ok(db) = db.lock() else { continue };
                ApiClient::from_settings(&db)
            };
            let v = match remote.fetch_view() {
                Ok(v) => v,
                Err(_) => continue, // 服务器不可达：静默跳过，下轮再试
            };
            {
                let Ok(db) = db.lock() else { continue };
                let _ = db.save_cached_view(&v);
            }
            let _ = app.emit("view-updated", &v);

            // 紧急态（呼吸灯）
            let urgent = v.get("urgent").and_then(|u| u.as_bool()).unwrap_or(false);
            if last_urgent != Some(urgent) {
                last_urgent = Some(urgent);
                let _ = app.emit("urgent-changed", urgent);
            }

            // 到期通知：视图内 dueAt 落在未来 30 分钟且未完成的任务
            let day_key = chrono::Local::now().format("%Y-%m-%d").to_string();
            if let Some(items) = v.get("items").and_then(|i| i.as_array()) {
                let now_ms = chrono::Local::now().timestamp_millis();
                for it in items {
                    let Some(due) = it.get("dueAt").and_then(|d| d.as_str()) else { continue };
                    let completed = it.get("completed").and_then(|c| c.as_bool()).unwrap_or(false);
                    if completed {
                        continue;
                    }
                    let Some(due_ms) = parse_local_ms(due) else { continue };
                    let diff_min = (due_ms - now_ms) / 60_000;
                    if !(0..=30).contains(&diff_min) {
                        continue;
                    }
                    let id = it.get("id").and_then(|i| i.as_i64()).unwrap_or(0);
                    let key = (id, day_key.clone());
                    if notified.contains(&key) {
                        continue;
                    }
                    notified.insert(key);
                    let title = it
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or("任务")
                        .to_string();
                    let hm = due
                        .split('T')
                        .nth(1)
                        .unwrap_or("")
                        .split(':')
                        .take(2)
                        .collect::<Vec<_>>()
                        .join(":");
                    use tauri_plugin_notification::NotificationExt;
                    let _ = app
                        .notification()
                        .builder()
                        .title("边芽 · 任务即将到期")
                        .body(format!("「{title}」将于 {hm} 到期"))
                        .show();
                }
            }
        }
    });
}

/// 解析 "2026-12-12T18:00"（或日期 → 当天 23:59）为本地毫秒时间戳
fn parse_local_ms(s: &str) -> Option<i64> {
    use chrono::NaiveDateTime;
    if s.len() == 10 {
        let d = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
        let dt = d.and_hms_opt(23, 59, 0)?;
        Some(dt.and_local_timezone(chrono::Local).single()?.timestamp_millis())
    } else {
        let dt = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").ok()?;
        Some(dt.and_local_timezone(chrono::Local).single()?.timestamp_millis())
    }
}
