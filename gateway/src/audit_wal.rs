use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio::fs::{OpenOptions, File};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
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
}

impl AuditWal {
    pub fn new(log_path: PathBuf) -> Self {
        Self { log_path }
    }

    pub async fn write_event(&self, payload: &serde_json::Value) -> Result<(), Box<dyn std::error::Error>> {
        // 1. Get the hash of the last event (or "genesis" if file is empty)
        let prev_hash = self.get_last_hash().await?;
        let event_id = Uuid::new_v4();
        let timestamp = Utc::now();

        // 2. Create a cryptographic hash of: prev_hash + timestamp + payload
        let data_to_hash = format!("{}{}{}", prev_hash, timestamp.to_rfc3339(), payload);
        let mut hasher = Sha256::new();
        hasher.update(data_to_hash.as_bytes());
        let current_hash = hex::encode(hasher.finalize());

        // 3. Construct the new event
        let event = AuditEvent {
            id: event_id,
            timestamp,
            previous_hash: prev_hash,
            current_hash: current_hash.clone(),
            payload: payload.clone(),
        };

        // 4. Append to the file as a single JSON line (JSONL format)
        let json_line = serde_json::to_string(&event)? + "\n";

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
            .await?;

        file.write_all(json_line.as_bytes()).await?;
        file.flush().await?;

        Ok(())
    }

    async fn get_last_hash(&self) -> Result<String, Box<dyn std::error::Error>> {
        let file = match File::open(&self.log_path).await {
            Ok(f) => f,
            Err(_) => return Ok("genesis".to_string()), // First event has no previous hash
        };

        let reader = BufReader::new(file);
        let mut lines = reader.lines();
        let mut last_hash = "genesis".to_string();

        // Read to the end of the file to find the last valid hash
        while let Some(line) = lines.next_line().await? {
            if let Ok(event) = serde_json::from_str::<AuditEvent>(&line) {
                last_hash = event.current_hash;
            }
        }

        Ok(last_hash)
    }
}