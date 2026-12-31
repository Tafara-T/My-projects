from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    # Credentials and signing keys are required from the runtime environment.
    DATABASE_URL: str
    CONTROL_PLANE_SECRET: str
    APPROVAL_TOKEN_SECRET: str

    NATS_URL: str = "nats://localhost:4222"
    NATS_SUBJECT_POLICY_UPDATE: str = "tafara.policy.update"
    NATS_SUBJECT_POLICY_REVOKE: str = "tafara.policy.revoke"

    CONTROL_PLANE_ALGORITHM: str = "HS256"
    CONTROL_PLANE_ISSUER: str = "tafara-control-plane"
    APPROVAL_TOKEN_ALGORITHM: str = "HS256"
    APPROVAL_TOKEN_ISSUER: str = "tafara-approval-plane"

    model_config = SettingsConfigDict(
        env_file=".env",
        env_file_encoding="utf-8",
        extra="ignore",
    )


settings = Settings()
