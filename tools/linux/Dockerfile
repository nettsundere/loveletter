# The Linux gate in a box: the same Ubuntu, GTK, libadwaita, Xvfb and AT-SPI
# that CI runs, so `cargo xtask linux` proves a change on this machine
# before CI does. The workspace is mounted at /work at run time.
#
# Ubuntu 26.04 carries GTK 4.22. From 4.22 on, GTK publishes a widget's
# identifier as its AT-SPI AccessibleId, which no screen reader reads aloud.
# The blackbox driver finds every control by that field, so the gate needs
# GTK 4.22 or later. The app itself still runs on GTK 4.14.
FROM ubuntu:26.04

ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential curl ca-certificates pkg-config git \
    libgtk-4-dev libadwaita-1-dev \
    tesseract-ocr tesseract-ocr-rus tesseract-ocr-chi-sim tesseract-ocr-jpn tesseract-ocr-kor \
    tesseract-ocr-ell tesseract-ocr-vie tesseract-ocr-ara tesseract-ocr-hin \
    xvfb dbus-x11 at-spi2-core xdotool xclip imagemagick lcov openbox \
    && rm -rf /var/lib/apt/lists/*

# The installer of one release of rustup, for the processor that the image
# is built for, checked against its SHA-256 before it runs. A test compares
# the release and both values with the other setup scripts'
# (xtask/src/checked_download.rs).
# The workspace pins the toolchain; rustup installs it on first use.
ARG RUSTUP_RELEASE=1.29.3
RUN case "$(uname -m)" in \
      x86_64) host=x86_64-unknown-linux-gnu; \
        sha256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55 ;; \
      aarch64) host=aarch64-unknown-linux-gnu; \
        sha256=9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282 ;; \
      *) echo "no checked rustup installer for $(uname -m)" >&2; exit 1 ;; \
    esac \
    && curl --proto '=https' --tlsv1.2 -sSfL --retry 3 -o /tmp/rustup-init \
      "https://static.rust-lang.org/rustup/archive/$RUSTUP_RELEASE/$host/rustup-init" \
    && echo "$sha256  /tmp/rustup-init" | sha256sum -c - \
    && chmod +x /tmp/rustup-init \
    && /tmp/rustup-init -y --profile minimal \
      --component rustfmt --component clippy --component llvm-tools-preview \
    && rm /tmp/rustup-init \
    && cargo install cargo-llvm-cov cargo-deny --locked

# The toolchain that `rust-toolchain.toml` names, with the components that
# the gate uses. The gate passes the name when it builds the image, so the
# layer is made again when the pin moves and at no other time. Without it,
# rustup downloaded the pinned toolchain at the start of every run: the
# container's rustup folder is not kept between runs.
ARG RUST_TOOLCHAIN=stable
RUN rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal \
    --component rustfmt --component clippy --component llvm-tools-preview --component rust-src

WORKDIR /work
