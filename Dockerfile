FROM rust:1.98-trixie AS backend
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --locked --release && strip target/release/obsidian-mcp target/release/obsidian-embed

FROM oven/bun:1.5.0 AS frontend
WORKDIR /web
COPY web/ ./
RUN bun install --frozen-lockfile && bun run build

FROM node:24-trixie-slim AS onnx
ADD --checksum=sha256:fe70e8de46560c57c2dfb7170770da32dbb21684504a5c904346c44a56e154f2 https://registry.npmjs.org/onnxruntime-node/-/onnxruntime-node-1.23.2.tgz /ort.tgz
RUN tar -xOf /ort.tgz "package/bin/napi-v6/linux/$(node -p process.arch)/libonnxruntime.so.1" > /libonnxruntime.so.1

FROM node:24-trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates python3 make g++ util-linux \
 && npm install -g obsidian-headless@0.0.14 && ob --version \
 && apt-get purge -y --auto-remove python3 make g++ && npm cache clean --force && rm -rf /var/lib/apt/lists/* \
 && install -d -o node -g node -m 700 /data
COPY --from=onnx /libonnxruntime.so.1 /app/libonnxruntime.so.1
ENV ORT_DYLIB_PATH=/app/libonnxruntime.so.1
ARG MINILM=https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/resolve/1110a243fdf4706b3f48f1d95db1a4f5529b4d41
ADD --chmod=0444 --checksum=sha256:6fd5d72fe4589f189f8ebc006442dbb529bb7ce38f8082112682524616046452 ${MINILM}/onnx/model.onnx /app/minilm/model.onnx
ADD --chmod=0444 --checksum=sha256:be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037 ${MINILM}/tokenizer.json /app/minilm/tokenizer.json
RUN chmod 0555 /app/minilm
WORKDIR /data
ENV HOME=/data
USER node
EXPOSE 8731
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD node -e "fetch('http://127.0.0.1:8731/health').then(r=>process.exit(r.ok?0:1))"
ENTRYPOINT ["/app/obsidian-mcp"]

FROM runtime
COPY --from=backend /build/target/release/obsidian-mcp /app/obsidian-mcp
COPY --from=backend /build/target/release/obsidian-embed /app/obsidian-embed
COPY --from=frontend /web/dist /app/web
