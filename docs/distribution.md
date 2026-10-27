# Public distribution

Status (2026-10-18): **private**. The repo, the apt suites and the ISOs stay on our own machines
(NAS, dev VM) until the checklist at the end is done. This file is the plan for the day it goes public.

## What Carbonian is

A **Debian derivative**, built as a Debian *blend*: Debian trixie as it is, plus the `carbonian-x86` /
`carbonian-pi2` apt suites with our own packages (shell, theme, desktop meta-package, greeter, backports
of tmux and neovim) pinned at 700. It is not a fork: we rebuild nothing of Debian's except a few
packages, and a Debian system becomes Carbonian by adding the suite and installing `carbonian-desktop` (`apt install --no-install-recommends carbonian-desktop`: the first install comes before 99carbonian makes apt lean)
(the "On a PC" path on the site). The live ISO is the same thing, made with live-build.

Wording to use: "Carbonian, based on Debian". Debian's trademark policy allows that; it does not allow
our logo to look like Debian's, nor calling Carbonian "Debian".

## Branding we can (and want to) change

All of it is ours to change in a derivative:

- Boot: isolinux splash and menu (`live/config/bootloaders/isolinux`), GRUB theme
  (`live/config/bootloaders/grub-pc/live-theme`, and `grub2-theme` for installed systems).
  Today both boot straight through with no menu; the remaining Debian splash header must go.
- Plymouth is not used: the console splash and the greeter are ours already.
- Installer: Debian Installer (d-i) takes a banner image and a colour theme (`debian-installer`
  build with our `banner.png`; the GTK frontend reads a theme). The alternative is Calamares, which
  is fully skinnable but brings Qt into the ISO. Decision pending: a d-i installer ISO next to the live one.
- `os-release`: still Debian's (fastfetch shows "Debian GNU/Linux 13"). An Carbonian one with
  `ID=carbonian`, `ID_LIKE=debian` must go in a package that diverts `/usr/lib/os-release` (base-files
  owns it). The fastfetch logo is ours already.

## Sources (licence obligations)

Shipping an ISO means distributing GPL binaries, so the matching sources must be offered:

- Debian's packages: keep the exact source packages of every binary on the ISO. live-build does it
  with `--source true` (a source ISO/tarball next to the image); alternatively mirror them in the
  `carbonian` archive. Pointing to Debian's archive is not enough on its own, since they expire from it.
- Our packages: the source packages are already in the archive (`dpkg-source` builds); the Git repo
  goes public with them.
- Our own code needs a licence before anything goes out. Pending; GPL-3.0-or-later is the natural fit
  for the shell (it links wlroots, MIT, so anything works), MIT or GPL for the scripts and theme.
- No private key in Git, ever. The archive key's public part (`carbonian.asc`) is published.

## Hosting

One service per name, the way Debian does it (www, deb, cdimage, salsa...): each can move to
another host without touching the others, and the site only points at the archive.

| Name | Serves | Where |
|---|---|---|
| carbonian.org | the site and the user documentation (install, palettes, keys) | NAS through the `carbonian-nas` Cloudflare tunnel; Cloudflare Pages later |
| deb.carbonian.org | the apt archive (`carbonian`, `carbonian-pi2`, `carbonian-x86`) | not yet: see below |
| cdimage.carbonian.org | the ISOs, `SHA256SUMS` and `SHA256SUMS.gpg` | Cloudflare R2, when public |
| carbonian.dev | developer documentation (factory, builds, decisions), made from `docs/` | for now a redirect to carbonian.org |
| carbonian.com.br, www.* | a redirect to carbonian.org | nginx on the NAS |
| code and bugs | GitHub, for now | |

While private, carbonian.org sits behind Cloudflare Access (the owner's e-mail only). apt cannot log
in to Access, so the archive is not on the tunnel: machines keep using the NAS over the LAN or
Tailscale. On going public, deb.carbonian.org opens on R2
(static files, no egress fees) and the sources files change to it.

Accounts and domains are the owner's (Cloudflare, the registrar, registro.br). The Cloudflare API
token lives in `~/.config/carbonian-cloudflare.env` in the factory (WSL), mode 600, never in Git.

## Repositories

Under the GitHub organisation **carbonian-org** (carbonian.org verified), the way small Debian
derivatives do it: a repository per thing with its own life, not one per package.

| Repository | What | Made from (here) |
|---|---|---|
| carbonian | the distribution: branding, palettes, carbonian-desktop, live ISO, factory, docs | the rest |
| shell | carbonian-shell, carbonian-ctl, notify, tray, gears | shell/ notify/ tray/ gears/ |
| packaging | the Debian packages Carbonian changes | factory/patches, factory/x86/neovim |
| website | carbonian.org | site/ |
| micro | Carbonian Micro (Buildroot) | its own repository |
| .github | the organisation's profile and community files | published |

No GitHub wiki: developer documentation is `docs/`, served as carbonian.dev.

## The name

The distribution was called **Obsian** (from obsidian) until 2026-10-18. A search that day found
obsian.com.br, a live Brazilian AI product for social media posts under the same name, so it was
renamed **Carbonian**, after carbonado, the black diamond of the Chapada Diamantina (BA). Its
default palette, Oliva, is a green diamond on carbonado black.

Search for "Carbonian", 2026-10-18 (web, USPTO via Justia, domains), not a legal clearance:

- No trademark and no product found named **CARBONIAN**.
- carbonian.org, .dev, .io, .net and .com.br: not registered. carbonian.com: parked (registrar
  landing page).
- **CARBONADO** itself is taken for software (Amazon's Carbonado data-access library and its
  trademark notice; a 2023 US application for software), so "Carbonado" is a palette name only.
- Other "Carbon" software marks exist (CARBON, CARBONMEDIA, CARBONMADE); "Carbonian" is a different
  word, but keep the identity distinct from them.

Before going public: a proper search in INPI (Brazil, class 9 and 42), WIPO Global Brand Database
and EUIPO TMview, ideally by an IP lawyer; register carbonian.org (or the domain chosen).

## Checklist to go public

State checked on 2026-10-18 (repo, archive, site, Cloudflare). Done is marked [x].

Blocking:

1. [x] **Licence: MIT** (2026-10-18), a `LICENSE` in each public repository. Was: no `LICENSE` at the top. shell, gears, notify, tray and devtools say MIT in
   `debian/copyright`; branding, theme, site, factory and scripts say nothing. Choose one for the
   whole tree, add it with SPDX headers. (`gears/LICENSE` names carbonian-shell.c: a copy to fix.)
2. [ ] **Corresponding source.** carbonian-pi2: 175 sources missing for its 1817 binaries (the
   Architecture: all packages taken as they are from Raspbian/Debian, and our dpkg-deb branding
   packages); carbonian-x86: 29 missing. Our packages need real source packages (or a tagged
   tarball per release); the imported ones need their .dsc mirrored next to them; the ISO a
   `--source true` image.
3. [ ] **The name.** INPI search and filing (classes 9 and 42); WIPO and EUIPO search.
   [x] carbonian.org, .dev, .com.br registered, DNS on Cloudflare.
4. [ ] **Signing identity.** The archive key's uid is still "Obsian Archive Signing Key
   <obsian@localhost>" and packages say "Carbonian Build <carbonian@localhost>". A new key
   (archive@carbonian.org) and real addresses (Cloudflare Email Routing on carbonian.org), before
   anyone outside trusts the old one.
5. [x] **Private details in the tree** (done 2026-10-18: public names, examples, an untracked live/local.env). Were: LAN addresses in 14 files, the os-release
   and motd among them; the tailnet name in the site; /home and C:\Users paths in 6 files. Move
   them to deb.carbonian.org / carbonian.org or to local config.
6. [x] **History.** Not published: `tools/split-repos.sh` makes the public repositories from this
   tree, each a fresh history of one commit. This repository stays private, as the working archive.

Before the first release:

7. [ ] **Branding left from Obsian.** The site's recordings (console, session, palettes) show the old
   name and lilac; the live ISO's isolinux and GRUB screens are Debian's; the Pi's kernel logo is
   compiled lilac. [x] os-release, issue, greeter, fastfetch say Carbonian.
8. [ ] **Version suffix** after the rename (decisions.md): `+carbonian` sorts before `+obsian`.
9. [ ] **Wording about Raspbian and Raspberry Pi** (site, README, package descriptions): "for the
   Raspberry Pi 2", not a product named after theirs; check their trademark rules.
10. [ ] **Hosting.** R2 bucket for cdimage and deb; `SHA256SUMS` signed; site on Pages; Access off
    for the site; the NAS no longer serving the public. [x] tunnel and Access for the private phase.
11. [ ] **GitHub.** Rename orianbsilva/obsian to carbonian (and obsian-micro), README, CONTRIBUTING,
    SECURITY (how to report), issues on.
12. [ ] **The live ISO** through its test cycle; the installer decision. 2026-10-19: the installer is
    `carbonian-install` in the live image (whole disk, UEFI, Debian's shim and GRUB), tested end to
    end in QEMU with UEFI (the disk boots alone and logs in); the ISO reaches the login screen in
    VirtualBox with UEFI since carbonian-splash 23 (before, the animation held the firmware's
    framebuffer and vboxvideo could not take the screen: only the background colour). Left: real
    machines, BIOS, Secure Boot on, VMware.
13. [x] **The login banner shows too much before login** (done: identity only, "full" opt-in). The fastfetch banner on tty1 (greeter)
    lists the exact kernel version, the IP, memory, disk and the package count to anyone at the
    screen, and to anyone who sees a screenshot of it. Before login: identity, not inventory (logo,
    OS, host model, tty); the full fastfetch after login, as now; the full banner before login as an
    opt-in in /etc/carbonian. The ssh banner is already only "Carbonian 13".
14. [ ] **Rufus in ISO mode.** Rufus copies the files to FAT32 and offers its own "persistent
    partition" (label persistence, `/ union`), which is what Carbonian reads. carbonian-persist
    should see that layout and point to Rufus' persistence instead of failing for lack of space;
    then test a stick written that way. DD mode is the tested path.
15. [ ] **Secure Boot without text.** Debian's signed GRUB is used (Secure Boot works); a quiet
    GRUB signed with a Carbonian key (MOK, enrolled once per machine) or a reviewed shim later.

Found in the review of 2026-10-19 (repositories, archive, site, the Dell):

16. [ ] **The archive's password in the live ISO.** While the archive is private, `live/local.auth`
    goes into the image as `/etc/apt/auth.conf.d/carbonian.conf` (root, 600): anyone with the ISO
    has the archive. Accepted for a controlled hand-out; the public ISO is built without it, and
    the password changed once the archive opens (every ISO handed out so far carries it).
17. [ ] **This repository's history** has 78 commits under a work address (the rest under the
    personal one). The public repositories come from `tools/split-repos.sh` with fresh histories
    (checked: only the personal address), so this one is never pushed anywhere public. The split
    repositories on GitHub are behind this tree: split again before the first release.
18. [ ] **Test-only pieces stay off users' machines.** carbonian-devtools (the boot recorder, the
    login typer that keeps a password in /etc/carbonian/autologin-test, 600) is not a dependency
    of carbonian-desktop; the Dell also has a NOPASSWD sudoers file made by hand. Neither goes
    into an image; the installer must not copy them from a live system that has them.
19. [ ] **A user name in host files.** `host/build-mirror.service` runs as `User=orian`: a
    template (`User=%i`) or a note, before the host files are published. [x] os-release's support
    and bug URLs point to carbonian-org; the build and Pi scripts no longer chown to a fixed user.
20. [x] **What answers from outside** (checked 2026-10-19): carbonian.org, www and cdimage redirect to
    Cloudflare Access; deb.carbonian.org answers 401, its key too; the GitHub repositories answer
    404 to anyone signed out; only the organisation's profile (`carbonian-org/.github`) is public,
    on purpose.
