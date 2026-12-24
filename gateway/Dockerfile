# Multi-stage build for TCDP Rust Gateway

# Stage 1: Builder (using latest stable Rust to match local Cargo.lock)
FROM rust:latest AS builder

WORKDIR /app

# Copy dependency manifests first (for better layer caching)
COPY Cargo.toml Cargo.lock ./

# Create a dummy main.rs to build dependencies
RUN mkdir src && echo "fn main() {}" > src/main.rs
RUN cargo build --release

# Copy actual source code and build
COPY src ./src
RUN touch src/main.rs && cargo build --release

# Stage 2: Runtime
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy the binary from builder
COPY --from=builder /app/target/release/tafara-gateway /app/tafara-gateway

# Create data directory for audit WAL
RUN mkdir -p /app/data

# Expose the gateway port
EXPOSE 3000

# Set environment variables
ENV RUST_LOG=info
ENV PORT=3000
ENV NATS_URL=nats://nats:4222

# Run the binary
CMD ["/app/tafara-gateway"]
