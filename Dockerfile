FROM rust:1.98-trixie AS backend
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --locked --release && strip target/release/obsidian-mcp

FROM oven/bun:1.5.0 AS frontend
WORKDIR /web
COPY web/ ./
RUN bun install --frozen-lockfile && bun run build

FROM node:24-trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates python3 make g++ util-linux \
 && npm install -g obsidian-headless@0.0.14 && ob --version \
 && apt-get purge -y --auto-remove make g++ && npm cache clean --force && rm -rf /var/lib/apt/lists/* \
 && install -d -o node -g node -m 700 /data
WORKDIR /data
ENV HOME=/data
USER node
EXPOSE 8731
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD node -e "fetch('http://127.0.0.1:8731/health').then(r=>process.exit(r.ok?0:1))"
ENTRYPOINT ["/app/obsidian-mcp"]

FROM runtime
COPY --from=backend /build/target/release/obsidian-mcp /app/obsidian-mcp
COPY --from=frontend /web/dist /app/web
