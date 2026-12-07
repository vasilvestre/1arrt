# MCP

`onerarrt mcp` speaks the Model Context Protocol over stdio. It runs in
two modes.

## Local database mode

Without `--url`, the process opens the SQLite database directly, the same way
the other CLI commands do.

```bash
onerarrt mcp
onerarrt mcp --allow-writes
```

This mode is for the machine that runs the server. It needs no API key and it
bypasses HTTP authentication.

## API key mode

With `--url`, every tool calls the running HTTP API with `X-Api-Key`. The
process no longer opens the database. The server enforces roles, quotas and
audit on each call.

```bash
ONERARRT_API_KEY=onr_... onerarrt mcp --url http://127.0.0.1:8096
```

`--api-key` also accepts the key. The environment variable keeps it out of the
process list.

### Create a key

Open **Settings > API keys** in the web UI. Give the key a name, pick the scope
and the role, and copy the key when it appears: the server shows it once.

The scope limits what the key can do:

- **Read only**: the key may only send `GET`, `HEAD` and `OPTIONS`. Any other
  request, such as a settings write or a media request, gets
  `403 {"error":"read-only API key"}`.
- **Read/write**: the key may write. What it may write still depends on its
  role and owner.

Give the MCP server a read-only key when the client only searches and reads
settings.

Pick a user to bind the key to that account. A bound key acts as the user:
requests and quotas use the user's name and id, and the user's role applies.
A key with no user is a server key: it keeps its own role and identifies as
`api:<name>`.

Or create an admin key with an existing admin session:

```bash
# Read-only key for a client that only searches and reads.
curl -sS -X POST http://127.0.0.1:8096/api/v1/api-keys \
  -H 'Content-Type: application/json' \
  -d '{"name": "mcp-read", "scope": "read"}'

curl -sS -X POST http://127.0.0.1:8096/api/v1/api-keys \
  -H 'Content-Type: application/json' \
  -d '{"name": "mcp", "role": "admin"}'

# Bound to a user: the role comes from that user.
curl -sS -X POST http://127.0.0.1:8096/api/v1/api-keys \
  -H 'Content-Type: application/json' \
  -d '{"name": "mcp", "user_id": "<user id from GET /api/v1/users>"}'
```

`scope` is `read` or `read_write`. When you omit it, the key is `read_write`.

The response holds the `key` once. Only an admin identity can list, create or
delete API keys.

## Client configuration

Claude Desktop and clients with the same `mcpServers` shape:

```json
{
  "mcpServers": {
    "onerarrt": {
      "command": "onerarrt",
      "args": ["mcp", "--url", "http://127.0.0.1:8096", "--allow-writes"],
      "env": { "ONERARRT_API_KEY": "onr_..." }
    }
  }
}
```

Drop `--allow-writes` to hide every write tool. Drop `--url` to use the local
database instead.

## Tools in API key mode

| Tool | What it does |
|---|---|
| `version` | server version |
| `whoami` | name and role of the API key |
| `health` | component health |
| `stats` | media counts |
| `library_list` | list media items, optional `kind` and `limit` |
| `settings_get` | read `general`, `metadata`, `requests`, `transcode` or `access` |
| `search_media` | search TMDB for a movie or series |
| `request_media` | create a request, `kind` is `movie` or `series` |
| `requests_list` | list requests |

With `--allow-writes`:

| Tool | What it does |
|---|---|
| `settings_set` | write `general`, `metadata`, `requests`, `transcode` or `completed-downloads`; needs an admin key |
| `request_approve` | approve a request by id |
| `request_decline` | decline a request by id |

`settings_set` never writes `access`: a wrong listen address or basic-auth
password would cut the server off.

`db_query`, `backup`, `restore` and `rebuild_index` exist only in local database
mode. An API key must not reach the database directly.

## Resources

`onerarrt://config` and `onerarrt://schema` work in both modes. In API key mode
they read `/api/v1/debug/config` and `/api/v1/debug/schema`.

## Permissions

`settings_set` and the request approval tools require `role: "admin"`. The
server checks the role on the call, not only in the MCP process. A key with
`role: "user"` can read settings, search and request media.

A read-only key cannot write at all. `request_media`, `request_approve`,
`request_decline` and `settings_set` fail with
`403 {"error":"read-only API key"}`, whatever the role. Give the client a
`read_write` key when it must request or change something.

Next:

```bash
ONERARRT_API_KEY=onr_... onerarrt mcp --url http://127.0.0.1:8096
```
