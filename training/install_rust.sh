# Sourced by the other scripts: installs Rust if it is missing, as on Kaggle.
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo > /dev/null; then
    curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal > /tmp/rustup.log 2>&1 \
        || { cat /tmp/rustup.log; echo "Could not install Rust. Is Internet on?" >&2; exit 1; }
fi
