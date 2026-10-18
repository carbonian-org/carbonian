# Carbonian live ISO (x86-64)

Debian 13 (trixie, amd64) with the Carbonian layer: the `carbonian-x86` suite of the Carbonian archive,
pinned above Debian, and `carbonian-desktop`. Boots to the Carbonian login screen; the live user is
**carbonian**, password **live** (live-config's default). Nothing is installed to disk.

    cd live && sudo ./build.sh        # -> carbonian-live-amd64.iso (lb clean, lb config, lb build)

Built with live-build on a Debian 13 machine. The archive key comes from the Carbonian archive at
build time (`auto/config`); the live system keeps the Carbonian source, so `apt` there sees the
same packages.
