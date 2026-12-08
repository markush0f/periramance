# Stage 1: build WASM demo directly from project source
FROM rust:1-slim AS builder

RUN apt-get update && apt-get install -y --no-install-recommends curl ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add wasm32-unknown-unknown \
    # shortcut: x86_64 prebuilt trunk binary, switch on TARGETARCH if deploying on ARM64
    && curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-gnu.tar.gz \
       | tar -xz -C /usr/local/bin trunk

WORKDIR /app
COPY Cargo.toml index.html Trunk.toml ./
COPY assets ./assets
COPY src ./src

RUN trunk build --release

# Stage 2: minimal static server (~15 MB)
FROM nginx:alpine

ENV ALLOWED_ORIGINS="https://tu-astro.com http://localhost:4321"

COPY deploy/nginx.conf.template /etc/nginx/templates/default.conf.template
COPY --from=builder /app/web-dist /usr/share/nginx/html

EXPOSE 80
