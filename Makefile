APP_NAME           ?= Gaksi
BIN_NAME           ?= gaksi
BUNDLE_ID          ?= dev.homin.gaksi
BUNDLED_CHARACTERS ?= go-gopher,rs-homin
VERSION            ?= $(shell awk -F'"' '/^version = / { print $$2; exit }' Cargo.toml)
ARCH               ?= $(shell uname -m)

DIST_DIR       ?= dist
APP_BUNDLE     := $(DIST_DIR)/$(APP_NAME).app
DMG_PATH       := $(DIST_DIR)/$(APP_NAME)-$(VERSION)-$(ARCH).dmg
ZIP_PATH       := $(DIST_DIR)/$(APP_NAME)-$(VERSION)-$(ARCH).zip
RELEASE_BIN    := target/release/$(BIN_NAME)

INFO_PLIST_IN  := packaging/macos/Info.plist.in
ENTITLEMENTS   := packaging/macos/Entitlements.plist
APP_ICON       := packaging/macos/AppIcon.icns

KEYS_DIR       ?= $(HOME)/Documents/apple-cert
CERT_P12       ?= $(KEYS_DIR)/DeveloperID.p12
CERT_CER       ?= $(KEYS_DIR)/developerID_application.cer
NOTARY_KEY     ?= $(KEYS_DIR)/AuthKey_54UQ65N542.p8
NOTARY_KEY_ID  ?= 54UQ65N542
NOTARY_ISSUER  ?= $(shell awk -F= '/^MACOS_NOTARY_ISSUER_ID=/{gsub(/\r/,""); print $$2; exit}' "$(KEYS_DIR)/.env" 2>/dev/null)
NOTARY_PROFILE ?=
SIGN_IDENTITY  ?=
INSTALL_DIR    ?= /Applications
P12_PASSWORD   ?= $(shell awk -F= '/^MACOS_SIGN_P12_PASSWORD=/{gsub(/\r/,""); print $$2; exit}' "$(KEYS_DIR)/.env" 2>/dev/null)
SITE_DIR       ?= site
SITE_PORT      ?= 8080
SITE_CHARACTERS ?=

define RESOLVE_SIGN_IDENTITY
if [ -n "$(SIGN_IDENTITY)" ]; then \
	ID="$(SIGN_IDENTITY)"; \
else \
	IDENTITIES="$$(security find-identity -v -p codesigning 2>/dev/null || true)"; \
	ID="$$(printf '%s\n' "$$IDENTITIES" | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -n 1)"; \
	if [ -z "$$ID" ]; then \
		ID="$$(printf '%s\n' "$$IDENTITIES" | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -n 1)"; \
		if [ -n "$$ID" ] && [ -f "$(CERT_P12)" ]; then \
			echo "Note: Using '$$ID' (for Developer ID distribution, run 'make import-cert' to import $(CERT_P12))."; \
		fi; \
	fi; \
	if [ -z "$$ID" ]; then \
		ID="-"; \
	fi; \
fi
endef

.PHONY: all help build dev test check icon bundle sign app dmg zip package notarize release import-cert signing-info install run site site-wasm site-characters site-serve site-clean clean clean-all

all: package

help:
	@echo "$(APP_NAME) ($(BUNDLE_ID)) v$(VERSION) - macOS build & packaging"
	@echo ""
	@echo "Targets:"
	@echo "  make              Build, bundle, sign, and create DMG (default: package)"
	@echo "  make build        Build release binary ($(RELEASE_BIN))"
	@echo "  make dev          Run app in debug mode (cargo run -p gaksi-app)"
	@echo "  make test         Run workspace tests"
	@echo "  make check        Run rustfmt check and clippy (-D warnings)"
	@echo "  make icon         Regenerate $(APP_ICON) from packaging/macos/app-icon.svg"
	@echo "  make app          Build and sign $(APP_BUNDLE)"
	@echo "  make dmg          Create and sign $(DMG_PATH)"
	@echo "  make zip          Create $(ZIP_PATH)"
	@echo "  make package      Build, sign .app, and create .dmg"
	@echo "  make notarize     Notarize and staple $(DMG_PATH) and $(APP_BUNDLE)"
	@echo "  make release      Full package + notarize"
	@echo "  make import-cert  Import $(CERT_P12) into login keychain"
	@echo "  make signing-info Show available signing identities and key files"
	@echo "  make install      Install $(APP_BUNDLE) to $(INSTALL_DIR)"
	@echo "  make run          Launch $(APP_BUNDLE)"
	@echo "  make site         Build WASM bundle and package character .gaksi files into $(SITE_DIR)/"
	@echo "  make site-wasm    Rebuild only $(SITE_DIR)/pkg via wasm-bindgen"
	@echo "  make site-characters Rebuild only $(SITE_DIR)/characters/*.gaksi"
	@echo "  make site-serve   Serve $(SITE_DIR)/ locally on http://127.0.0.1:$(SITE_PORT)"
	@echo "  make site-clean   Remove generated $(SITE_DIR)/pkg and $(SITE_DIR)/characters"
	@echo "  make clean        Remove $(DIST_DIR)"
	@echo "  make clean-all    Remove $(DIST_DIR) and Cargo target/"
	@echo ""
	@echo "Variables:"
	@echo "  BUNDLED_CHARACTERS Characters bundled into .app (default: $(BUNDLED_CHARACTERS))"
	@echo "  SIGN_IDENTITY     Override codesign identity (default: auto-detect)"
	@echo "  CERT_P12          Path to PKCS#12 cert (default: $(CERT_P12))"
	@echo "  NOTARY_KEY        Path to .p8 API key (default: $(NOTARY_KEY))"
	@echo "  NOTARY_KEY_ID     App Store Connect Key ID (default: $(NOTARY_KEY_ID))"
	@echo "  NOTARY_ISSUER     App Store Connect Issuer UUID (required unless NOTARY_PROFILE is set)"
	@echo "  NOTARY_PROFILE    notarytool keychain profile name (optional)"

build:
	cargo build --release -p gaksi-app

dev:
	cargo run -p gaksi-app

test:
	cargo test --workspace

check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings

icon:
	./scripts/generate-icon.sh

bundle: build
	@test -f "$(APP_ICON)" || (echo "Missing $(APP_ICON); run 'make icon' first." >&2; exit 1)
	@rm -rf "$(APP_BUNDLE)"
	@mkdir -p "$(APP_BUNDLE)/Contents/MacOS" "$(APP_BUNDLE)/Contents/Resources/assets/characters"
	@cp "$(RELEASE_BIN)" "$(APP_BUNDLE)/Contents/MacOS/$(BIN_NAME)"
	@chmod +x "$(APP_BUNDLE)/Contents/MacOS/$(BIN_NAME)"
	@cp "$(APP_ICON)" "$(APP_BUNDLE)/Contents/Resources/AppIcon.icns"
	@for char in $$(printf '%s' "$(BUNDLED_CHARACTERS)" | tr ',' ' '); do \
		test -f "assets/characters/$$char/model.yaml" || (echo "Missing character assets/characters/$$char/model.yaml" >&2; exit 1); \
		ditto "assets/characters/$$char" "$(APP_BUNDLE)/Contents/Resources/assets/characters/$$char"; \
	done
	@printf 'APPL????' > "$(APP_BUNDLE)/Contents/PkgInfo"
	@sed -e 's|@APP_NAME@|$(APP_NAME)|g' \
	     -e 's|@BIN_NAME@|$(BIN_NAME)|g' \
	     -e 's|@BUNDLE_ID@|$(BUNDLE_ID)|g' \
	     -e 's|@VERSION@|$(VERSION)|g' \
	     "$(INFO_PLIST_IN)" > "$(APP_BUNDLE)/Contents/Info.plist"
	@plutil -lint "$(APP_BUNDLE)/Contents/Info.plist"

sign: bundle
	@$(RESOLVE_SIGN_IDENTITY); \
	echo "Signing $(APP_BUNDLE) with identity: $$ID"; \
	if [ "$$ID" = "-" ]; then \
		codesign --force --sign - --entitlements "$(ENTITLEMENTS)" "$(APP_BUNDLE)"; \
	else \
		codesign --force --options runtime --timestamp --entitlements "$(ENTITLEMENTS)" --sign "$$ID" "$(APP_BUNDLE)"; \
	fi
	@codesign --verify --deep --strict --verbose=2 "$(APP_BUNDLE)"

app: sign

dmg: app
	@rm -rf "$(DIST_DIR)/.dmg-stage" "$(DMG_PATH)"
	@mkdir -p "$(DIST_DIR)/.dmg-stage"
	@ditto "$(APP_BUNDLE)" "$(DIST_DIR)/.dmg-stage/$(APP_NAME).app"
	@ln -s /Applications "$(DIST_DIR)/.dmg-stage/Applications"
	@hdiutil create -volname "$(APP_NAME)" -srcfolder "$(DIST_DIR)/.dmg-stage" -ov -format UDZO "$(DMG_PATH)"
	@rm -rf "$(DIST_DIR)/.dmg-stage"
	@$(RESOLVE_SIGN_IDENTITY); \
	if [ "$$ID" != "-" ]; then \
		echo "Signing $(DMG_PATH) with identity: $$ID"; \
		codesign --force --timestamp --sign "$$ID" "$(DMG_PATH)"; \
		codesign --verify --verbose=2 "$(DMG_PATH)"; \
	fi

zip: app
	@rm -f "$(ZIP_PATH)"
	@ditto -c -k --keepParent "$(APP_BUNDLE)" "$(ZIP_PATH)"
	@echo "Created $(ZIP_PATH)"

package: app dmg

notarize: dmg
	@if ! codesign -dvv "$(APP_BUNDLE)" 2>&1 | grep -q "Authority=Developer ID Application:"; then \
		echo "Error: $(APP_BUNDLE) is not signed with a 'Developer ID Application' certificate."; \
		codesign -dvv "$(APP_BUNDLE)" 2>&1 || true; \
		echo "Run 'make import-cert' to import $(CERT_P12) and re-run 'make notarize'."; \
		exit 1; \
	fi
	@if [ -n "$(NOTARY_PROFILE)" ]; then \
		xcrun notarytool submit "$(DMG_PATH)" --keychain-profile "$(NOTARY_PROFILE)" --wait; \
	else \
		if [ ! -f "$(NOTARY_KEY)" ]; then \
			echo "Error: Notary key not found at $(NOTARY_KEY)"; \
			exit 1; \
		fi; \
		if [ -z "$(NOTARY_ISSUER)" ]; then \
			echo "Error: NOTARY_ISSUER is required when NOTARY_PROFILE is not set."; \
			echo "Example: make notarize NOTARY_ISSUER=<your-issuer-uuid>"; \
			exit 1; \
		fi; \
		xcrun notarytool submit "$(DMG_PATH)" --key "$(NOTARY_KEY)" --key-id "$(NOTARY_KEY_ID)" --issuer "$(NOTARY_ISSUER)" --wait; \
	fi
	@xcrun stapler staple "$(APP_BUNDLE)"
	@xcrun stapler staple "$(DMG_PATH)"
	@spctl -a -vvv -t exec "$(APP_BUNDLE)"

release: package notarize

import-cert:
	@if [ ! -f "$(CERT_P12)" ]; then \
		echo "Error: PKCS#12 file not found at $(CERT_P12)"; \
		exit 1; \
	fi
	@if [ -n "$(P12_PASSWORD)" ]; then \
		security import "$(CERT_P12)" -k "$(HOME)/Library/Keychains/login.keychain-db" -P "$(P12_PASSWORD)" -T /usr/bin/codesign -T /usr/bin/security; \
	elif [ -n "$$P12_PASSWORD" ]; then \
		security import "$(CERT_P12)" -k "$(HOME)/Library/Keychains/login.keychain-db" -P "$$P12_PASSWORD" -T /usr/bin/codesign -T /usr/bin/security; \
	else \
		security import "$(CERT_P12)" -k "$(HOME)/Library/Keychains/login.keychain-db" -T /usr/bin/codesign -T /usr/bin/security; \
	fi
	@if [ -f "$(CERT_CER)" ]; then \
		security import "$(CERT_CER)" -k "$(HOME)/Library/Keychains/login.keychain-db" || true; \
	fi
	@security find-identity -v -p codesigning

signing-info:
	@echo "=== Keychain Codesigning Identities ==="
	@security find-identity -v -p codesigning || true
	@echo ""
	@echo "=== Resolved Default Identity ==="
	@$(RESOLVE_SIGN_IDENTITY); echo "$$ID"
	@echo ""
	@echo "=== Key Files in $(KEYS_DIR) ==="
	@for f in "$(CERT_P12)" "$(CERT_CER)" "$(NOTARY_KEY)"; do \
		if [ -f "$$f" ]; then \
			echo "  [OK]      $$f"; \
		else \
			echo "  [MISSING] $$f"; \
		fi; \
	done

install: app
	@rm -rf "$(INSTALL_DIR)/$(APP_NAME).app"
	@ditto "$(APP_BUNDLE)" "$(INSTALL_DIR)/$(APP_NAME).app"
	@echo "Installed to $(INSTALL_DIR)/$(APP_NAME).app"

run: app
	@open "$(APP_BUNDLE)"

site:
	@SITE_DIR="$(SITE_DIR)" SITE_CHARACTERS="$(SITE_CHARACTERS)" ./scripts/build-site.sh

site-wasm:
	@SITE_DIR="$(SITE_DIR)" ./scripts/build-site.sh --wasm-only

site-characters:
	@SITE_DIR="$(SITE_DIR)" SITE_CHARACTERS="$(SITE_CHARACTERS)" ./scripts/build-site.sh --characters-only

site-serve:
	@echo "Serving $(SITE_DIR)/ at http://127.0.0.1:$(SITE_PORT)"
	@python3 -m http.server "$(SITE_PORT)" --bind 127.0.0.1 --directory "$(SITE_DIR)"

site-clean:
	@rm -rf "$(SITE_DIR)/pkg" "$(SITE_DIR)/characters"

clean:
	@rm -rf "$(DIST_DIR)"

clean-all: clean
	@cargo clean
