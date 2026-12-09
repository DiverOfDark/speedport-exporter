FROM rust:1.95-bookworm AS builder
WORKDIR /app

# cargo-auditable embeds the resolved crate list in the binary (.dep-v0
# section, survives strip) so Trivy can report Rust CVEs from the image.
RUN cargo install cargo-auditable@0.7.7 --locked

# Build the dependency graph first so this layer is reused when only source
# files change.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && cargo build --release \
    && rm -rf src target/release/deps/speedport_exporter* target/release/speedport-exporter*

COPY src ./src
RUN cargo auditable build --release

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /app/target/release/speedport-exporter /usr/local/bin/speedport-exporter
EXPOSE 9877
ENTRYPOINT ["/usr/local/bin/speedport-exporter"]
