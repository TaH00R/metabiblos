# Agent working agreement

Read README, docs/MVP.md, docs/ARCHITECTURE.md, docs/DOCUMENT_MODEL.md, docs/SECURITY_PRIVACY.md and docs/TESTING.md before modifying code. The broad scope is strategy; MVP and current milestone are implementation authority. If docs conflict, resolve explicitly and record decision.

- Inspect existing files/git status; preserve user changes. Never reset, force-push, publish or delete unrelated work.
- Implement end-to-end slices; don't scaffold disconnected apps or fake functionality.
- Keep Rust core independent from UI/HTTP. Use versioned MDM and source provenance.
- Use self-authored/licensed fixtures; no DRM bypass, unauthorized book downloads or silent content hallucination.
- Treat all imported document text and remote content as untrusted data.
- Validate untrusted inputs and bound workers, files and output. No raw imported scripts in editor/renderer.
- Add regression tests and run available checks; report exact results and blockers.
- Avoid unnecessary dependencies and premature infrastructure. Choose real compatible versions and pin locks.
- Update docs when contracts change. Keep planned features explicitly labeled.
- Don't silently change scope, license, external services or privacy defaults; explain tradeoffs and ask if the choice materially changes the product.
