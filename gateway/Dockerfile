# Stage 1: Build
FROM rust:1.77-alpine AS builder
WORKDIR /app
# Install musl-tools for static linking
RUN apk add --no-cache musl-dev
COPY Cargo.toml Cargo.lock ./
# Build dependencies first for caching
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release
# Copy actual source and build
COPY src ./src
RUN touch src/main.rs && cargo build --release

# Stage 2: Runtime (Distroless/Alpine minimal)
FROM alpine:3.19
RUN apk add --no-cache ca-certificates
WORKDIR /app
COPY --from=builder /app/target/release/tafara-gateway /app/tafara-gateway
# Run as non-root user
USER 1000:1000
ENTRYPOINT ["/app/tafara-gateway"]