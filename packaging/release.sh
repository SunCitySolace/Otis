#!/usr/bin/env bash
# The release routine. Between releases, add a line or two under "## [Unreleased]" in
# CHANGELOG.md for anything a user would notice. Then, from a clean master:
#
#   1. packaging/release.sh X.Y.Z    check, set the version, date the changelog, commit, tag
#   2. git push origin master vX.Y.Z
#   3. packaging/release.sh aur      checksum and test-build the tag, commit it to the AUR clone
#   4. git -C ~/aur/otis push
#
# A packaging-only fix: raise pkgrel in packaging/aur/PKGBUILD, commit and push, then steps 3-4.
# One-time setup: git clone ssh://aur@aur.archlinux.org/otis.git ~/aur/otis  (or set AUR_DIR)
set -euo pipefail
cd "$(dirname "$0")/.."

AUR_DIR=${AUR_DIR:-$HOME/aur/otis}
REPO=https://github.com/SunCitySolace/Otis

die() {
  echo "release: $*" >&2
  exit 1
}

release() {
  local v=$1
  [[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "version must look like 1.2.3"
  [[ $(git branch --show-current) == master ]] || die "not on master"
  [[ -z $(git status --porcelain) ]] || die "commit or stash your changes first"
  ! git rev-parse -q --verify "refs/tags/v$v" >/dev/null || die "tag v$v already exists"
  awk '/^## \[Unreleased\]/ { on = 1; next } /^## / { on = 0 } on && NF { found = 1 } END { exit !found }' \
    CHANGELOG.md || die "CHANGELOG.md has nothing under ## [Unreleased]"

  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo test

  sed -i "0,/^version = .*/s//version = \"$v\"/" Cargo.toml
  cargo check --quiet # updates Cargo.lock to the new version
  sed -i -e "s/^pkgver=.*/pkgver=$v/" -e "s/^pkgrel=.*/pkgrel=1/" packaging/aur/PKGBUILD
  sed -i "s/^## \[Unreleased\]$/## [Unreleased]\n\n## [$v] - $(date +%F)/" CHANGELOG.md
  # A link definition must not follow a list item directly, or Markdown joins it to the item.
  tail -n1 CHANGELOG.md | grep -q '^\[' || echo >>CHANGELOG.md
  echo "[$v]: $REPO/releases/tag/v$v" >>CHANGELOG.md

  git commit -qam "Release v$v"
  git tag -a "v$v" -m "Otis $v"
  echo "Tagged v$v. Next: git push origin master v$v && packaging/release.sh aur"
}

aur() {
  [[ -d $AUR_DIR/.git ]] || die "no AUR clone at $AUR_DIR (git clone ssh://aur@aur.archlinux.org/otis.git $AUR_DIR)"
  local tmp
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  cp packaging/aur/PKGBUILD "$tmp/"
  # Downloads the pushed tag's tarball, so this also proves the tag is on GitHub.
  (cd "$tmp" && updpkgsums && makepkg --force --cleanbuild)
  cp "$tmp/PKGBUILD" "$AUR_DIR/PKGBUILD"
  cd "$AUR_DIR"
  makepkg --printsrcinfo >.SRCINFO
  local ver
  ver=$(sed -n 's/^\tpkgver = //p' .SRCINFO)-$(sed -n 's/^\tpkgrel = //p' .SRCINFO)
  git add PKGBUILD .SRCINFO
  git commit -qm "Update to $ver"
  echo "Committed $ver to $AUR_DIR. Review, then: git -C $AUR_DIR push"
}

case ${1:-} in
  aur) aur ;;
  [0-9]*) release "$1" ;;
  *) die "usage: packaging/release.sh X.Y.Z | aur" ;;
esac
