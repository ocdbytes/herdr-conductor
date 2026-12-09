#!/bin/sh
# Puts the two programs of the plugin into target/release.
#
# Herdr runs this as the build command of the plugin, at `herdr plugin
# install` and at every `herdr plugin update`. It downloads the programs of
# the release that herdr-plugin.toml names, for this OS and CPU. If that
# does not work, it builds them from source, which needs Rust.
set -eu

cd "$(dirname "$0")/.."

# Where the releases are. A test sets it to a folder (file://...).
releases=${HERDR_CONDUCTOR_RELEASES:-https://github.com/ocdbytes/herdr-conductor/releases/download}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' herdr-plugin.toml | head -n 1)

# Prints the Rust target that has released programs for this machine.
target() {
    case "$(uname -s) $(uname -m)" in
        "Darwin arm64") echo aarch64-apple-darwin ;;
        "Darwin x86_64") echo x86_64-apple-darwin ;;
        "Linux x86_64") echo x86_64-unknown-linux-musl ;;
        "Linux aarch64" | "Linux arm64") echo aarch64-unknown-linux-musl ;;
        *) return 1 ;;
    esac
}

# Prints the SHA-256 of the file $1.
sha256() {
    if command -v sha256sum > /dev/null 2>&1; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | cut -d ' ' -f 1
}

# Downloads the programs into target/release. Fails if there is no release
# for this machine, or if the download is not what the release published.
download() {
    name=$(target) || {
        echo "no released programs for $(uname -s) $(uname -m)"
        return 1
    }
    archive="herdr-conductor-$version-$name.tar.gz"
    url="$releases/v$version/$archive"
    curl -fsSL --retry 2 -o "$work/$archive" "$url" || {
        echo "cannot download $url"
        return 1
    }
    curl -fsSL --retry 2 -o "$work/sum" "$url.sha256" || {
        echo "cannot download $url.sha256"
        return 1
    }
    [ "$(cut -d ' ' -f 1 "$work/sum")" = "$(sha256 "$work/$archive")" ] || {
        echo "$archive does not have the published SHA-256"
        return 1
    }
    tar -xzf "$work/$archive" -C "$work" herdr-conductor herdr-conductor-tui || return 1
    # The program must run on this machine and be the version asked for.
    [ "$("$work/herdr-conductor" -V)" = "herdr-conductor $version" ] || {
        echo "the downloaded program does not run as version $version"
        return 1
    }
    mkdir -p target/release || return 1
    mv "$work/herdr-conductor" "$work/herdr-conductor-tui" target/release/
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if download; then
    echo "downloaded herdr-conductor $version"
    exit 0
fi

echo "building from source"
if ! command -v cargo > /dev/null 2>&1; then
    echo "cargo not found: install Rust 1.89 or newer (https://rustup.rs), then install the plugin again" >&2
    exit 1
fi
cargo build --release --locked -p conductor-cli -p conductor-tui
