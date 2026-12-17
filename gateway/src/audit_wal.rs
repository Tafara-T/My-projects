use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use serde::Serialize;
use std::path::Path;

pub struct AuditWal {
    file: Mutex<File>,
}

impl AuditWal {
    pub async fn new(path: impl AsRef<Path>) -> Result<Self, std::io::Error> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await?;
        Ok(Self { file: Mutex::new(file) })
    }

    /// Writes the event and fsyncs. If this fails, the caller MUST fail closed.
    pub async fn write_event<T: Serialize>(&self, event: &T) -> Result<(), std::io::Error> {
        let mut json = serde_json::to_vec(event)?;
        json.push(b'\n');
        
        let mut file = self.file.lock().await;
        file.write_all(&json).await?;
        file.sync_all().await?; // CRITICAL: Force physical write to disk
        Ok(())
    }
}