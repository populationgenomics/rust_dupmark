# ------------------------------------------------------------------------------
# Stage 1: Build Environment
# ------------------------------------------------------------------------------
# We use the official Rust image as our builder. It provides cargo, rustc, etc.
FROM rustlang/rust:nightly-bookworm AS builder

# htslib (and its underlying libz-sys) requires cmake, a C/C++ compiler, 
# and zlib development headers to build successfully.
RUN apt-get update && apt-get install -y \
    cmake \
    build-essential \
    zlib1g-dev \
    libbz2-dev \
    liblzma-dev \
    libcurl4-openssl-dev \
    libclang-dev \
    && rm -rf /var/lib/apt/lists/*

# Set our working directory
WORKDIR /usr/src/dupmark

# Copy the actual source code into the container
# If this was a massive project we would copy Cargo.toml/Cargo.lock and 
# build a dummy file to cache dependencies, but for a single file this is fine.
COPY dupmark .

# Compile the application in release mode
# This will output the compiled binary at target/release/dupmark
RUN cargo build --release

# ------------------------------------------------------------------------------
# Stage 2: Minimal Runtime Environment
# ------------------------------------------------------------------------------
# We use debian:bookworm-slim to dramatically reduce the final image size.
# It strips out the Rust toolchain and unnecessary cache layers.
FROM debian:bookworm-slim

# Install the runtime shared libraries that the compiled htslib may depend on
RUN apt-get update && apt-get install -y \
    zlib1g \
    libbz2-1.0 \
    liblzma5 \
    libcurl4 \
    && rm -rf /var/lib/apt/lists/*

# Create a non-root user to run the tool safely
RUN useradd -m dupuser
USER dupuser
WORKDIR /home/dupuser

# Copy the compiled executable from the builder stage
COPY --from=builder /usr/src/dupmark/target/release/dupmark /usr/local/bin/dupmark

# Tell Docker what command to run by default when a container is started
ENTRYPOINT ["dupmark"]
CMD ["--help"]
