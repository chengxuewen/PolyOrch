# Docker & Network Constraints

> Topic file, loaded on demand (not in opencode.json instructions). Generic container, cache,
> proxy and process-management constraints.

## Volume Mount Performance

- Bind mounts on macOS can be slow for build-heavy trees. Keep build artifacts inside named
  volumes or the image, and bind-mount only source.
- Tools installed ad-hoc inside a recreated container (`apt install` debuggers/profilers) are lost;
  install debug tooling in the Dockerfile dev target instead.

## Container builds

- Keep both native and pixi/npm fallback paths documented; never make one toolchain manager the
  only way to build.
- Persist package-manager caches across container rebuilds (Rust cargo registry/git, npm cache,
  pixi cache) or use a bake-stage image.

## Proxy and local-network pitfalls

- When `http_proxy` is set, `curl http://127.0.0.1:<port>` may walk into the proxy and time out;
  use `curl --noproxy "*" http://127.0.0.1:<port>/`.
- Container tcpdump source IPs are NAT-rewritten; filter by source port when diagnosing loops.

## Process management

- NEVER `pgrep -f`/`pkill -f` with a pattern that matches your own command line (self-kill); use
  `pgrep -x <exact-name>` or exclude your own PID.
- Killing and relaunching in one shell command can kill the just-started process; launch with
  `setsid nohup ... < /dev/null & disown` and verify in a separate call.
- In `set -euo pipefail` cleanup, suffix `pkill`/`pgrep` with `|| true`; wrap long commands with
  `timeout -k 5 <sec>`.
