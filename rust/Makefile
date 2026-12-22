CARGO := $(HOME)/.cargo/bin/cargo

.PHONY: check check-x11 bench

check:
	$(CARGO) test
	$(CARGO) clippy --all-targets -- -D warnings

check-x11:
	bash tests/x11_smoke.sh

bench:
	bash tools/bench.sh --pid $$(pgrep -f 'isla-dinamica' | head -1) --seconds 10
