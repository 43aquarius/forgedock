# ForgeDock

Engineering-grade multi-node MCP runtime in Rust.

## Quick Start

```bash
# 1. Check & build
cargo check --workspace

# 2. Run local all-in-one mode
cargo run -p forgedock-cli -- local --workspace . --token my-secret

# 3. Open Runtime Console
# http://127.0.0.1:8765/
```

## Multi-Node Mode

```bash
# On Hub (VPS)
forgedock hub --listen 0.0.0.0:8765 --token my-secret

# On Node (Windows / macOS / Linux)
forgedock node --hub ws://<hub-ip>:8765/ws/node --id win-dev --workspace . --token my-secret
```
