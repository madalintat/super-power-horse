# Changelog

## 0.9.0 (unreleased)

Packages, so it installs like any other program.

- An Arch package: `packaging/arch/PKGBUILD` builds `horse` from a tagged release and installs it with its launcher entry, icon, licence and the Omarchy bar widget (linked in by hand, see the install message).
- An AppImage for other Linux, built by `tools/check-package.sh`.
- `horse --version` (also `-V`) says which version this is.
- Models is a board you read at a glance: what fills the graphics card now, with Unload, then one line per job with its model, whether it is in memory, asleep or loading, its size, and the job in use lit; a line opens only the models that can do that job, with where each runs and whether it fits now. Missing jobs say so on their own line. Getting more, and every model on disk (with Remove from list, files kept), moved to This computer in the full app.
- Everything from slices 1 to 8 so far: the local address, the dropdown, Draw, recordings into words, Read aloud, Talk, your models, first run and the full app with every sheet.
