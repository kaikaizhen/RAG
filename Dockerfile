# API 映像。建置階段用本機原生架構（BUILDPLATFORM）交叉編譯成目標架構，避免在模擬器下編譯。
# 共用函式庫 library-rs 是私有儲存庫，容器內不帶憑證：相依套件先在本機 `cargo vendor --locked <資料夾>`，
# 再以具名 context 傳入：
#   docker build --platform linux/amd64 --build-context vendor=<資料夾> -t rag-api:<tag> .
FROM --platform=$BUILDPLATFORM rust:1-bookworm AS build
ARG TARGETARCH
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends cmake gcc-x86-64-linux-gnu gcc-aarch64-linux-gnu libc6-dev-amd64-cross libc6-dev-arm64-cross && rm -rf /var/lib/apt/lists/*
RUN case "$TARGETARCH" in \
      amd64) echo x86_64-unknown-linux-gnu > /target ;; \
      arm64) echo aarch64-unknown-linux-gnu > /target ;; \
      *) echo "不支援的架構: $TARGETARCH" >&2; exit 1 ;; \
    esac && rustup target add "$(cat /target)"
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
    CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
COPY --from=vendor / /vendor
RUN printf '%s\n' \
      '[source.crates-io]' 'replace-with = "vendored-sources"' \
      '[source."git+https://github.com/kaikaizhen/library-rs.git?branch=develop"]' \
      'git = "https://github.com/kaikaizhen/library-rs.git"' 'branch = "develop"' 'replace-with = "vendored-sources"' \
      '[source.vendored-sources]' 'directory = "/vendor"' > "$CARGO_HOME/config.toml"
COPY Cargo.toml Cargo.lock ./
COPY src ./src
# 編譯時內嵌的檔案（src/lib.rs 的 include_str!）
COPY appsettings.json ./appsettings.json
COPY docs/legacy-dotnet/openapi ./docs/legacy-dotnet/openapi
RUN cargo build --release --locked --bin rag --target "$(cat /target)" \
    && cp "target/$(cat /target)/release/rag" /rag

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home rag
WORKDIR /app
COPY --from=build /rag /app/rag
COPY appsettings.json /app/appsettings.json
COPY Configuration /app/Configuration
USER rag
# 容器預設監聽 80（環境變數 BIND 可改；程式本身不設 BIND 時預設是 0.0.0.0:8006）
ENV BIND=0.0.0.0:80
EXPOSE 80
ENTRYPOINT ["/app/rag"]
