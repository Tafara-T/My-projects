use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs::{OpenOptions, File};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex; // F4 FIX
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub previous_hash: String,
    pub current_hash: String,
    pub payload: serde_json::Value,
}

#[derive(Clone)]
pub struct AuditWal {
    log_path: PathBuf,
    file_lock: Arc<Mutex<()>>, // F4 FIX: Prevent concurrent write corruption
}

impl AuditWal {
    pub fn new(log_path: PathBuf) -> Self {
        Self {
            log_path,
            file_lock: Arc::new(Mutex::new(())),
        }
    }

    pub async fn write_event(&self, payload: &serde_json::Value) -> Result<(), Box<dyn std::error::Error>> {
        let _lock = self.file_lock.lock().await; // F4 FIX: Acquire exclusive lock

        let prev_hash = self.get_last_hash().await?;
        let event_id = Uuid::new_v4();
        let timestamp = Utc::now();

        let data_to_hash = format!("{}{}{}", prev_hash, timestamp.to_rfc3339(), payload);
        let mut hasher = Sha256::new();
        hasher.update(data_to_hash.as_bytes());
        let current_hash = hex::encode(hasher.finalize());

        let event = AuditEvent {
            id: event_id,
            timestamp,
            previous_hash: prev_hash,
            current_hash: current_hash.clone(),
            payload: payload.clone(),
        };

        let json_line = serde_json::to_string(&event)? + "\n";

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
            .await?;

        file.write_all(json_line.as_bytes()).await?;
        file.flush().await?;
        file.sync_all().await?; // F4 FIX: Guarantee durable disk synchronization

        Ok(())
    }

    async fn get_last_hash(&self) -> Result<String, Box<dyn std::error::Error>> {
        let file = match File::open(&self.log_path).await {
            Ok(f) => f,
            Err(_) => return Ok("genesis".to_string()),
        };

        let reader = BufReader::new(file);
        let mut lines = reader.lines();
        let mut last_hash = "genesis".to_string();

        while let Some(line) = lines.next_line().await? {
            if let Ok(event) = serde_json::from_str::<AuditEvent>(&line) {
                last_hash = event.current_hash;
            }
        }

        Ok(last_hash)
    }
}
