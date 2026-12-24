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
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates python3 python3-venv make g++ util-linux \
 && npm install -g obsidian-headless@0.0.14 && ob --version \
 && apt-get purge -y --auto-remove make g++ && npm cache clean --force && rm -rf /var/lib/apt/lists/* \
 && install -d -o node -g node -m 700 /data
RUN python3 -m venv /app/env && /app/env/bin/pip install --no-cache-dir onnxruntime==1.23.2 tokenizers==0.22.1 numpy==2.3.5
ENV OBSIDIAN_PYTHON=/app/env/bin/python
ARG MINILM=https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/resolve/1110a243fdf4706b3f48f1d95db1a4f5529b4d41
ADD --chmod=0444 --checksum=sha256:6fd5d72fe4589f189f8ebc006442dbb529bb7ce38f8082112682524616046452 ${MINILM}/onnx/model.onnx /app/minilm/model.onnx
ADD --chmod=0444 --checksum=sha256:be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037 ${MINILM}/tokenizer.json /app/minilm/tokenizer.json
WORKDIR /data
ENV HOME=/data
USER node
EXPOSE 8731
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD node -e "fetch('http://127.0.0.1:8731/health').then(r=>process.exit(r.ok?0:1))"
ENTRYPOINT ["/app/obsidian-mcp"]

FROM runtime
COPY --from=backend /build/target/release/obsidian-mcp /app/obsidian-mcp
COPY --from=frontend /web/dist /app/web
