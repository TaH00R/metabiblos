# Local HTTP API v1

JSON UTF-8, snake_case endpoint segments and camelCase JSON; stable version prefix /api/v1. IDs opaque; timestamps UTC ISO 8601. Local server binds loopback by default. Local mode uses a per-launch secret or same-origin session protection plus CSRF/origin checks; hosted mode requires robust auth and per-project authorization.

| Method/path | Contract |
|---|---|
| GET /health | process live |
| GET /ready | storage and workers ready |
| POST /api/v1/imports | multipart file + options; 202 job ID |
| GET /api/v1/jobs/{id} | state, phase, progress, diagnostics, result |
| POST /api/v1/jobs/{id}/cancel | cancel idempotently |
| GET /api/v1/projects | paginated project metadata |
| GET /api/v1/projects/{id} | project metadata/current revision |
| GET /api/v1/projects/{id}/document | MDM snapshot plus ETag |
| PUT /api/v1/projects/{id}/document | validated full snapshot, If-Match mandatory |
| GET /api/v1/projects/{id}/assets/{assetId} | safe asset bytes and MIME |
| GET /api/v1/themes | allowed theme descriptors |
| PUT /api/v1/projects/{id}/theme | validated tokens, revision check |
| POST /api/v1/projects/{id}/preview | preview revision and theme |
| POST /api/v1/projects/{id}/exports | format/revision/theme; 202 job |
| GET /api/v1/exports/{id}/download | authorized artifact attachment |
| DELETE /api/v1/projects/{id} | remove project and schedule cleanup |

Example job:
```json
{"id":"job-id","state":"running","phase":"reconstruct","progress":0.6,"diagnostics":[]}
```
Error shape:
```json
{"error":{"code":"UNSUPPORTED_ENCRYPTED_INPUT","message":"This book is encrypted.","requestId":"request-id","retryable":false}}
```
HTTP 400 invalid input, 401 unauthenticated, 403 denied, 404 nonexistent/not visible, 409 conflict, 412 stale revision, 413 too large, 415 unsupported media, 422 invalid model, 429 quota, 500 generic, 503 unavailable. Never expose paths or stack traces. Poll jobs initially; SSE optional later. Upload streaming limits before allocation; artifact download uses safe names. No arbitrary file path parameters. Preview rendered in isolated sandboxed frame/origin; never inject imported HTML into Studio DOM. Generate OpenAPI and contract tests as implementation evolves.

## Implementation notes (0.2)
Everything in the table is implemented in `apps/server`, plus `GET /api/v1/previews/{id}`, whose URL the preview call returns.

- **Session.** Each launch prints a link with a random key. Opening it sets an HttpOnly, SameSite=Strict cookie. `/health`, `/ready` and static Studio files need no session.
- **Changes** also need the header `X-Metabiblos: 1`. The server never answers a CORS preflight, so other sites cannot send it. `Host` and `Origin` must be a loopback name with the right port.
- **Bind address.** Non-loopback addresses are refused because there are no accounts.
- **Missing `If-Match`** is 400 `IF_MATCH_REQUIRED`; an outdated one is 412 `STALE_REVISION`. ETags are revision IDs, shared by the document and the theme.
- **Edits cannot change** the book ID, sources or asset list (422).
- **Jobs** are polled. Two run at once and 16 may be active; more get 429. After a restart, unfinished jobs report `INTERRUPTED`.
- **Exports** are kept until the server restarts, the project is deleted, or 20 newer exports exist. Downloads are always `application/octet-stream` attachments.
- **`GET /projects`** takes `limit` (1-200, default 50) and `offset`.
- An OpenAPI file is not generated yet. The contract is covered by `apps/cli/tests/http.rs`.
- **Preview** takes an optional `theme`. With `styleOnly: true` it returns `css` and `bodyClass` instead of a URL; the Studio posts these to the open preview so it changes without a reload.
- **Preview pictures** are served at `/preview-files/{previewId}/{hash}.{ext}` without the session cookie, because the sandboxed preview has no origin and sends none. The random preview ID is the key, and only pictures of that preview's book are served.
- **Preview messages.** The page posts `{mbb: "ready"}` when loaded and `{mbb: name, value}` when the reader changes `size`, `leading`, `mode` or `place:…`. The Studio answers "ready" with `{restore: {size, leading, mode, place}}` and stores these in the browser, not on the server.
- **Theme fields** added since the first version all have defaults, so older themes load: `align`, `hyphenate`, `dropCaps`, `headingScale`, `letterSpacing`, `figures`, `figureWidth`, `adaptPictures`, `links`, `titlePage`, `reading`, `contents`.
