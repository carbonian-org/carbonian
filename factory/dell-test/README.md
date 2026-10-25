# A test factory on a spare x86 machine (the Dell, 25/10/2026)

Builds the native sources for amd64 only, from the clones, and publishes nothing: no `sync.sh`, no
`--publish`, no signing key, no NAS. It is a check that the factory scripts and the sources build on
a plain Debian 13, not a second factory.

1. `sudo apt install sbuild mmdebstrap reprepro devscripts schroot`; `sudo mkdir /srv/build && sudo chown $USER /srv/build`
   (the scripts still name `/srv/build`); the subdirectories `rebuild.sh --check` lists; `ln -s .../factory/sbuildrc ~/.sbuildrc`.
2. A host file (`factory-test.conf.example` here), used with `CARBONIAN_FACTORY_CONF=...`.
3. `factory/mk-chroot.sh debian amd64` (about 30 s, 455 MB).
4. `test-archive-proxy.py` (as root): a read-only forwarder on 127.0.0.1:8089 to https://deb.carbonian.org with apt's own credentials
   (`/etc/apt/auth.conf.d/carbonian.conf`, read at run time, never printed). It stands in for `carbonian-repo-http.service`. The archive
   answers Python's default User-Agent with 403, so the script sends an apt-like one.
5. `test-build-all.sh`: `dpkg-source` and `factory/build.sh x86` for notify, tray, gears and devtools (the shell the same way, by hand).

Result of the first run: shell 0.24.59, notify 0.2.4, tray 0.1.5, gears 0.1.5 and devtools 0.6.2 all built in 37 to 68 s each with 0
compiler warnings. The shell's binary was 301,272 bytes, the same as the PC's build of the same commit.
