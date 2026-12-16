# WebRTC relay (TURN)

Lauwk includes Coturn in its container image. Direct WebRTC calls use STUN; TURN is enabled when the following environment variables are configured:

| Variable | Purpose |
|---|---|
| `TURN_ENABLED` | Set to `true` to start Coturn. |
| `TURN_URLS` | Comma-separated public URLs, for example `turn:turn.example.net:3478?transport=udp,turn:turn.example.net:3478?transport=tcp`. |
| `TURN_SHARED_SECRET` | Random secret of at least 32 characters. Coturn and Lauwk must use the same value. |
| `TURN_REALM` | TURN authentication realm, preferably the relay hostname. |
| `TURN_EXTERNAL_IP` | Public IP advertised by Coturn. For a NAT mapping, use `public-ip/private-ip`. |
| `TURN_PORT` | Listener port; defaults to `3478`. |
| `TURN_MIN_PORT` / `TURN_MAX_PORT` | UDP relay range; defaults to `49160`–`49200`. |

Example:

```dotenv
TURN_ENABLED=true
TURN_URLS=turn:turn.example.net:3478?transport=udp,turn:turn.example.net:3478?transport=tcp
TURN_SHARED_SECRET=replace-with-a-random-secret-of-at-least-32-characters
TURN_REALM=turn.example.net
TURN_EXTERNAL_IP=203.0.113.10
TURN_PORT=3478
TURN_MIN_PORT=49160
TURN_MAX_PORT=49200
```

Allocate and forward **UDP and TCP 3478**, plus **UDP 49160–49200**, to the container. Set the relay hostname to DNS-only (not proxied by Cloudflare); standard Cloudflare HTTP proxying does not relay TURN traffic. Ensure the public IP and port mappings are reachable from the internet.

The API issues one-hour, per-user TURN credentials using the shared-secret HMAC mechanism. The shared secret is never returned to browsers. If TURN is not enabled, Lauwk still attempts direct STUN connectivity, but calls cannot be guaranteed behind restrictive NATs or firewalls.
