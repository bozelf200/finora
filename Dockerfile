FROM rust:1.88-slim AS builder

WORKDIR /src/backend-rust
COPY backend-rust/Cargo.toml backend-rust/Cargo.lock* ./
COPY backend-rust/src ./src
RUN cargo build --release --locked || cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 financeos

WORKDIR /app
COPY --from=builder /src/backend-rust/target/release/finance-os-server /usr/local/bin/finance-os-server
COPY frontend/static/ /app/frontend/static/
COPY README.md /app/README.md

RUN mkdir -p /app/data && chown -R financeos:financeos /app/data
USER financeos

ENV FINANCE_BIND_HOST=0.0.0.0
ENV FINANCE_PORT=3000
ENV FINANCE_DB_PATH=/app/data/finance-os.sqlite
ENV FINANCE_FRONTEND_DIST=/app/frontend/static

EXPOSE 3000
CMD ["finance-os-server"]
