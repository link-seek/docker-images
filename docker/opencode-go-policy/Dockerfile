# opencode-go-policy: static musl binary on scratch, no Linux userspace.
# digest-exempt: builder stage (rust toolchain, not published)
FROM rust:alpine@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915 AS builder
RUN apk add --no-cache musl-dev
WORKDIR /app
COPY docker/opencode-go-policy/Cargo.toml docker/opencode-go-policy/Cargo.lock* ./
# cache deps
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs && cargo build --release --target x86_64-unknown-linux-musl 2>/dev/null || true
COPY docker/opencode-go-policy/src ./src
COPY docker/opencode-go-policy/guard ./guard
RUN touch src/*.rs && cargo build --release --target x86_64-unknown-linux-musl

FROM scratch
COPY --from=builder /app/target/x86_64-unknown-linux-musl/release/opencode-go-policy /opg
COPY docker/opencode-go-policy/guard/rules.json /app/rules.json
COPY docker/opencode-go-policy/guard/models.json /app/models.json
COPY docker/opencode-go-policy/guard/models-denied.json /app/models-denied.json
ENV RULES_FILE=/app/rules.json
ENV MODELS_FILE=/app/models.json
ENV MODELS_DENIED_FILE=/app/models-denied.json
ENV LISTEN=0.0.0.0:4000
EXPOSE 4000
ENTRYPOINT ["/opg"]
