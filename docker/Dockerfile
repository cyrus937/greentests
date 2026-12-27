# ── Stage 1: Build Rust binaries ──────────────────────────────────────
FROM rust:1.82-bookworm AS rust-builder

WORKDIR /build
COPY Cargo.toml Cargo.lock* ./
COPY crates/ crates/

# Build release binary. The `server` feature is needed for `greentests serve`
# (used by docker-compose); the REST server is frozen but kept buildable.
RUN cargo build --release -p greentests-cli --features server --bin greentests \
    && strip target/release/greentests

# ── Stage 2: Python + final image ─────────────────────────────────────
FROM python:3.12-slim-bookworm

# Install system dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    git \
    && rm -rf /var/lib/apt/lists/*

# Copy Rust binary
COPY --from=rust-builder /build/target/release/greentests /usr/local/bin/greentests

# Install Python AI layer
WORKDIR /app
COPY pyproject.toml README.md ./
COPY python/ python/

RUN pip install --no-cache-dir . \
    && pip install --no-cache-dir sentence-transformers

# Pre-download the default embedding model
RUN python -c "from sentence_transformers import SentenceTransformer; SentenceTransformer('all-MiniLM-L6-v2')"

# Default working directory for mounted projects
WORKDIR /project

ENTRYPOINT ["greentests"]
CMD ["--help"]
