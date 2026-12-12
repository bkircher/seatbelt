.PHONY: all test build install clean uninstall

BINARY := target/release/seatbelt
INSTALL_BIN := $(HOME)/bin

all: test build

test:
	cargo test
	cargo lint

build:
	cargo build --release

install: build
	mkdir -p "$(INSTALL_BIN)"
	install -m 0755 "$(BINARY)" "$(INSTALL_BIN)/seatbelt"

clean:
	cargo clean

uninstall:
	@if [ -e "$(INSTALL_BIN)/seatbelt" ]; then \
		rm "$(INSTALL_BIN)/seatbelt"; \
	fi
