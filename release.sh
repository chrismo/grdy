#!/usr/bin/env bash
set -euo pipefail

if [ $# -eq 0 ]; then
    echo "Usage: $0 <version>" >&2
    echo "Example: $0 0.1.0" >&2
    exit 1
fi

VERSION="$1"
TAG="v$VERSION"

if [[ ! $VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Error: version must look like 0.1.0 (no leading 'v'), got '$VERSION'" >&2
    exit 1
fi

if [ ! -t 0 ]; then
    echo "Error: release.sh asks for confirmation; run it from an interactive terminal" >&2
    exit 1
fi

# Refuse before changing anything if the tag is already taken
if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || git ls-remote --exit-code --tags origin "$TAG" >/dev/null; then
    echo "Error: tag $TAG already exists" >&2
    exit 1
fi

# Ensure we're on main
BRANCH=$(git branch --show-current)
if [ "$BRANCH" != "main" ]; then
    echo "Warning: not on main branch (currently on '$BRANCH')" >&2
    read -p "Continue anyway? [y/N] " -n 1 -r
    echo
    if [[ ! $REPLY =~ ^[Yy]$ ]]; then
        exit 1
    fi
fi

# Check for uncommitted changes
if ! git diff-index --quiet HEAD --; then
    echo "Error: uncommitted changes present" >&2
    exit 1
fi

# Check changelog
if ! grep -qF "[$VERSION]" CHANGELOG.md; then
    echo "Warning: CHANGELOG.md has no entry for $VERSION" >&2
    read -p "Continue anyway? [y/N] " -n 1 -r
    echo
    if [[ ! $REPLY =~ ^[Yy]$ ]]; then
        exit 1
    fi
fi

read -p "Is the changelog up to date? [y/N] " -n 1 -r
echo
if [[ ! $REPLY =~ ^[Yy]$ ]]; then
    echo "Update CHANGELOG.md and try again." >&2
    exit 1
fi

# Update version in Cargo.toml, Cargo.lock, and README.md
echo "Updating Cargo.toml to version $VERSION..."
sed -i '' "s/^version = \".*\"/version = \"$VERSION\"/" Cargo.toml

echo "Updating Cargo.lock..."
cargo update --workspace --offline --quiet

echo "Running tests..."
cargo test --locked --quiet

echo "Updating README.md install example..."
sed -i '' "s/bash -s v[0-9]*\.[0-9]*\.[0-9]*/bash -s v$VERSION/" README.md

# Commit the version bump if there are changes
if ! git diff --quiet Cargo.toml Cargo.lock README.md; then
    git add Cargo.toml Cargo.lock README.md
    git commit -m "Bump version to $VERSION"
fi

echo "Creating tag $TAG..."
git tag "$TAG"

echo "Pushing commit and tag..."
git push origin "$BRANCH"
git push origin "$TAG"

echo "Released $TAG"
