from pydantic_settings import BaseSettings, SettingsConfigDict

class Settings(BaseSettings):
    DATABASE_URL: str = "postgresql+asyncpg://tafara:tafara_dev_password@localhost:5432/tafara_v01"
    NATS_URL: str = "nats://localhost:4222"
    NATS_SUBJECT_POLICY_UPDATE: str = "tafara.policy.update"
    NATS_SUBJECT_POLICY_REVOKE: str = "tafara.policy.revoke"
    
    # v0.1: Shared secret for NATS control plane messages (HS256)
    CONTROL_PLANE_SECRET: str = "tafara-nats-control-plane-shared-secret-v01"
    CONTROL_PLANE_ALGORITHM: str = "HS256"
    CONTROL_PLANE_ISSUER: str = "tafara-control-plane"

    model_config = SettingsConfigDict(env_file=".env", env_file_encoding="utf-8", extra="ignore")

settings = Settings()