STUDIO := apps/studio
PW := cd $(STUDIO) && npx playwright test --workers 2

.PHONY: build web dev check test e2e e2e-studio e2e-web e2e-chromium e2e-firefox audit bench broken-pdfs fixtures golden

build:
	cd $(STUDIO) && npm run build
	cargo build --workspace

# The website, as static files in apps/web/dist.
web:
	python3 apps/web/build.py

dev:
	cd $(STUDIO) && npm run build
	cargo build --release
	target/release/metabiblos serve

check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cd $(STUDIO) && npm run typecheck && npm run lint

test:
	cargo test --workspace
	cd $(STUDIO) && npm run test

# The four parts are independent and run side by side.
e2e: build web
	$(MAKE) -j4 e2e-studio e2e-web e2e-chromium e2e-firefox
e2e-studio:
	$(PW) studio.spec.ts --project=chromium --output test-results/studio
e2e-web:
	$(PW) --project=web-chromium --project=web-firefox --output test-results/web
e2e-chromium:
	$(PW) export.spec.ts --project=chromium --output test-results/chromium
e2e-firefox:
	$(PW) export.spec.ts --project=firefox --output test-results/firefox

audit:
	cd $(STUDIO) && npm audit
	cargo deny check

bench:
	cargo build --release
	python3 benchmarks/run.py

# Pass CORPUS=folder to use files you already have.
broken-pdfs:
	cargo build --release
	python3 benchmarks/broken_pdfs.py $(if $(CORPUS),--dir "$(CORPUS)")

fixtures:
	python3 fixtures/generate.py

golden:
	UPDATE_GOLDEN=1 cargo test --workspace
