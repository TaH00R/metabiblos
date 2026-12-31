# Security, privacy and publishing rights

## Threat model
Untrusted PDFs, EPUB/ZIP archives, HTML, metadata, filenames, external URLs and plugins may attempt path traversal, decompression bombs, XXE, XSS, SSRF, resource exhaustion, parser exploitation or data exfiltration. Hosted users may attempt cross-tenant access. Imported source material can contain prompt injection; treat it as data, never agent instructions.

## Required controls
- Detect type with bounded probes; deny encryption/DRM bypass; reject malformed archive names, absolute paths, symlinks, duplicate canonical names and traversal.
- Limit compressed and expanded bytes, entry count, nesting, image dimensions, parse time, memory, worker concurrency, output size and total disk usage. Proposed initial configurable caps: 50 MiB input, 250 MiB expanded, 5,000 entries, 60s worker timeout, 512 MiB worker memory; validate with corpus and adjust. Limits must actually be enforced, not merely config fields. Implemented: 60 s and 1 GiB per import (Linux), raised from 512 MiB when PDF pages began to be drawn for their pictures.
- Run risky parsing in subprocess with minimal privileges, no network, restricted workspace; hosted workers require OS/container isolation, no host sockets/secrets, resource enforcement.
- Disable external entity resolution and remote asset loading by default. URL import later needs allowlisted schemes, private/link-local/loopback/metadata IP block, redirect and DNS rebinding protection, bounded streaming; never execute remote JS.
- Escape content in renderer; sanitize links (no javascript/data except controlled image uses), HTML/CSS; reject executable SVG or rasterize in isolation. CSP and sandbox preview; avoid inline script where possible; generated offline script fixed and trusted with safe JSON escaping.
- Local server loopback, strict Host/Origin checks, no permissive CORS, session/CSRF protection; hosted TLS, authentication, object ownership checks, roles, quotas and rate limits.
- Separate artifacts by owner and project; unpredictable IDs not authorization. Downloads as attachments with safe filename/MIME.
- Dependency audits and SBOM, pinned versions, reproducible build where practical. No unlicensed bundled fonts/models/assets.
- Secrets from environment/secret store; never commit or log. Logs avoid book text, prompts, user identifiers where unnecessary.

- The sandboxed book page makes no requests. It names the picture it needs by ID in a message, and the Studio fetches it with the session cookie, checks that the message came from its own frame, and hands over the bytes. No book content is served without the cookie except the preview page, whose URL holds a random ID.

## Privacy
The Studio keeps books only while it runs, in memory and in a temporary folder only the user can open (on Linux and macOS; elsewhere the system's own temporary folder rules apply). Local import and offline export are default. No telemetry without opt-in. AI off by default; cloud processing requires consent describing provider and content shared. Prefer minimum necessary passages, support model/provider disable. Retention and delete policies documented; user can export originals, MDM and annotations. Hosted backups encrypted and tested; deletion eventually removes backup copies per disclosed schedule.

## Publishing
Respect copyright, licenses, contract terms and accessibility exceptions in applicable jurisdictions; not a legal determination tool. Private conversion does not automatically grant public distribution rights. No DRM removal, catalog scraping or unauthorized downloads. Public publishing requires rights confirmation and visibility settings; license/attribution preserved. Public hosting should provide reporting/removal workflow and abuse controls before release.

## Security acceptance
Negative fixtures for archive traversal, bombs, giant images, XML entities, invalid URLs, XSS in text/metadata/theme and cross-project IDs. Verify no network during local conversion. Verify cancel/timeouts clean temp files and release workers. Hosted mode cannot launch until isolation and authorization tests pass.
