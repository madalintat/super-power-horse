# Changelog

## 0.9.0 (unreleased)

Packages, so it installs like any other program.

- An Arch package: `packaging/arch/PKGBUILD` builds `horse` from a tagged release and installs it with its launcher entry, icon, licence and the Omarchy bar widget (linked in by hand, see the install message).
- An AppImage for other Linux, built by `tools/check-package.sh`.
- `horse --version` (also `-V`) says which version this is.
- Everything from slices 1 to 8 so far: the local address, the dropdown, Draw, recordings into words, Read aloud, Talk, your models, first run and the full app with every sheet.
