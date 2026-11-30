#!/bin/sh
# Installs or updates heffatron2000 on macOS and puts the ht2 command on PATH.
#
#   curl -fsSL https://raw.githubusercontent.com/OliverHeffernan/heffatron2000/main/scripts/install.sh | sh
#
# Run it again to update to the latest release.
# Environment:
#   HT2_APP_DIR=<dir>       install the app there instead of /Applications
#   HT2_NO_MODIFY_PATH=1    do not add ~/.local/bin to your shell profile
#   HT2_RELEASE_URL=<url>   download from somewhere else (for testing)
set -eu

APP=heffatron2000.app
ASSET=heffatron2000-macos-universal.app.tar.gz
DEFAULT_URL=https://github.com/OliverHeffernan/heffatron2000/releases/latest/download
MARKER='# added by the heffatron2000 installer'

tmp=''
stage=''
old=''
dest=''

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

cleanup() {
	# Interrupted between moving the old app aside and moving the new one in.
	if [ -n "$old" ] && [ -e "$old" ] && [ ! -e "$dest" ]; then mv "$old" "$dest"; fi
	if [ -n "$stage" ]; then rm -rf "$stage"; fi
	if [ -n "$tmp" ]; then rm -rf "$tmp"; fi
}

fetch() {
	if [ "$base" = "$DEFAULT_URL" ]; then
		curl -fsSL --proto '=https' --proto-redir '=https' --tlsv1.2 -o "$2" "$1"
	else
		curl -fsSL -o "$2" "$1"
	fi || die "Could not download $1"
}

add_to_path() {
	bin=$HOME/.local/bin
	case ":$PATH:" in *":$bin:"*) return ;; esac
	# shellcheck disable=SC2016 # written literally so the profile expands it
	line='export PATH="$HOME/.local/bin:$PATH"'
	if [ "${HT2_NO_MODIFY_PATH:-}" = 1 ]; then
		say "$bin is not on your PATH. Add this to your shell profile to run ht2:"
		say "  $line"
		return
	fi
	case $(basename "${SHELL:-sh}") in
		zsh) profile=$HOME/.zprofile ;;
		# A new ~/.bash_profile would stop bash reading an existing ~/.profile.
		bash) if [ -f "$HOME/.bash_profile" ] || [ ! -f "$HOME/.profile" ]; then
			profile=$HOME/.bash_profile
		else
			profile=$HOME/.profile
		fi ;;
		*) profile=$HOME/.profile ;;
	esac
	if ! grep -qF "$MARKER" "$profile" 2>/dev/null; then
		printf '\n%s %s\n' "$line" "$MARKER" >>"$profile"
		say "Added $bin to PATH in $profile."
	fi
	say "Open a new terminal to use ht2 (or run: $line)."
}

main() {
	[ "$(uname -s)" = Darwin ] || die "This installer is for macOS. On Windows use install.ps1."
	macos=$(sw_vers -productVersion)
	[ "${macos%%.*}" -ge 13 ] || die "heffatron2000 needs macOS 13 or later (this Mac has $macos)."
	case $(uname -m) in
		arm64) chip='Apple silicon' ;;
		*) chip=Intel ;;
	esac
	say "Installing the universal build of heffatron2000 (native on Apple silicon and Intel; this Mac is $chip)."

	base=${HT2_RELEASE_URL:-$DEFAULT_URL}
	base=${base%/}
	if [ -n "${HT2_APP_DIR:-}" ]; then
		dir=$HT2_APP_DIR
	elif [ -w /Applications ]; then
		dir=/Applications
	else
		dir=$HOME/Applications
		say "/Applications is not writable, so installing to $dir instead."
	fi
	mkdir -p "$dir"
	dir=$(cd "$dir" && pwd)
	dest=$dir/$APP

	# Capture ps first so the grep below never sees itself.
	procs=$(ps -axww -o command=)
	if printf '%s\n' "$procs" | grep -qF "$dest/Contents/MacOS/"; then
		die "heffatron2000 is running from $dest. Quit heffatron2000 first, then run this again."
	fi

	trap cleanup EXIT
	trap 'exit 1' HUP INT TERM
	tmp=$(mktemp -d "${TMPDIR:-/tmp}/ht2-install.XXXXXX")

	fetch "$base/latest.json" "$tmp/latest.json"
	version=$(plutil -extract version raw -o - "$tmp/latest.json" 2>/dev/null) ||
		die "Could not read the version from latest.json."
	say "Downloading heffatron2000 $version..."
	fetch "$base/$ASSET" "$tmp/$ASSET"

	list=$(tar -tzf "$tmp/$ASSET") || die "The download is not a valid archive."
	[ -n "$list" ] || die "The download is empty."
	if printf '%s\n' "$list" | grep -Ev '^heffatron2000\.app(/|$)' | grep -q . ||
		printf '%s\n' "$list" | grep -Eq '(^|/)\.\.(/|$)'; then
		die "The download contains files outside $APP, so it was not installed."
	fi
	mkdir "$tmp/x"
	tar -xzf "$tmp/$ASSET" -C "$tmp/x" || die "Could not extract the download."
	new=$tmp/x/$APP
	[ -f "$new/Contents/MacOS/margin" ] || die "The download has no Contents/MacOS/margin, so it was not installed."
	codesign --verify --deep --strict "$new" || die "The app's code signature is invalid, so it was not installed."
	# xattr -dr fails when no file has the attribute, which is the normal case for curl downloads.
	xattr -dr com.apple.quarantine "$new" 2>/dev/null || true

	previous=''
	if [ -e "$dest" ]; then
		previous=$(plutil -extract CFBundleShortVersionString raw -o - "$dest/Contents/Info.plist" 2>/dev/null || true)
	fi

	# Stage next to the destination so the swap is two renames on one volume.
	stage=$dir/.$APP.new.$$
	old=$dir/.$APP.old.$$
	rm -rf "$stage" "$old"
	mv "$new" "$stage" || die "Could not copy the app into $dir."
	if [ -e "$dest" ]; then
		mv "$dest" "$old" || die "Could not move the old app aside; it was left in place."
	fi
	if ! mv "$stage" "$dest"; then
		if [ -e "$old" ]; then mv "$old" "$dest"; fi
		die "Could not move the new app into $dir; the old one was restored."
	fi
	stage=''
	rm -rf "$old"
	old=''

	# Builds without the CLI ignore --cli and exit quietly, so check the link too.
	{ "$dest/Contents/MacOS/margin" --cli install && [ -L "$HOME/.local/bin/ht2" ]; } ||
		die "The app is installed, but installing ht2 failed."
	add_to_path

	say ''
	if [ -n "$previous" ]; then
		say "Updated heffatron2000 from $previous to $version in $dest."
	else
		say "Installed heffatron2000 $version in $dest."
	fi
	say "Open it from Launchpad or Finder, or run: open \"$dest\""
	say ''
	say "Note: heffatron2000 is ad-hoc signed and not notarised by Apple. Downloads made with curl are"
	say "not quarantined, and this script cleared the quarantine flag anyway. If you download the DMG in"
	say "a browser instead, run: xattr -dr com.apple.quarantine \"$dest\""
	say "or open it once and allow it in System Settings > Privacy & Security > Open Anyway."
}

main "$@"
