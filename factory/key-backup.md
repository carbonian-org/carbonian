# Backing up the archive signing key and reprepro (H3)

The archive cannot be rebuilt without two things that live only in WSL on the PC:

- the signing keys in `GNUPGHOME=/srv/build/carbonian/gnupg`. Every installed machine and every ISO
  trusts the archive through them; losing them means re-keying every machine by hand.
- reprepro's `conf/` and `db/` in `/srv/build/carbonian/repo` (which version is in which suite).
  The packages themselves can be rebuilt, but the db is the record of what was published.

## The keys

| Key | Fingerprint (public) | Use |
|---|---|---|
| Obsian Archive Signing Key `<obsian@localhost>`, ed25519, expires 2029-10-12 | `A511 9AE1 5236 83EB 51CD  68DC 5A07 FDF0 9908 A748` | retired: signed every suite until 18/11/2026; still in carbonian-archive-keyring.gpg (to be dropped) |
| Carbonian Archive Signing Key `<archive@carbonian.org>`, ed25519, expires 2029-10-17 | `85D2 8FA9 931C 3664 9E7D  EF0A F994 7024 C67A BBA6` | **signs every suite alone since 18/11/2026** (`SignWith` in `conf/distributions`) |

Both are backed up, with their revocation certificates. Check the fingerprints of a restored key
against this table.

The Android release key (03/11; the user's decision: the factory's, kept like the archive keys, never in a repository):
`/srv/build/carbonian/apk/carbonian-release.keystore`, alias `carbonian`, RSA 4096, valid to 2126, `CN=Carbonian`, its password in
`keystore.pass` beside it (mode 600). Certificate SHA-256 `5693f04ab7ec8ecb80d460f4213b17ce16895022b07cccc5c5d3bf9203f3ffba`. It signs
carbonian-vr-phone's `hmd-native.apk` (branding/apk-build.sh). Android only updates an app signed with the same key: once phones have the
app it must never change, so it is backed up with the others (`carbonian-archive-apk-key-<date>.tar.gpg`, the same passphrase); restore
by unpacking that tar into `/srv/build/carbonian/` (mode 700 directory, 600 files) and check the SHA-256 above with `keytool -list -v`.

## Making the backup (the user runs this, on a terminal)

```sh
wsl -d Debian
~/src/carbonian/factory/key-backup.sh /mnt/e/carbonian-keys carbonian-nas:carbonian/backup/keys
```

(`/mnt/e` is the USB stick's drive letter as WSL sees it; take the stick offline afterwards.)

What it does:

1. Checks every destination first (writable, no backup of today already there).
2. Pipes `gpg --export-secret-keys --armor` into `gpg --symmetric` (AES256, SHA512 S2K, maximum
   iteration count). gpg asks for the passphrase on the terminal (loopback pinentry, in a throwaway
   gpg home so nothing is cached). The passphrase is never on the command line or in the
   environment, never stored; no clear copy of the keys is ever written.
3. Decrypts the file again at once (you type the passphrase again) and checks it holds every
   secret key fingerprint: a mistyped passphrase shows up now, not on restore day.
4. The same for the revocation certificates (`openpgp-revocs.d`): four prompts in all, one passphrase.
5. Exports the public keys and the ownertrust, and tars `conf/` and `db/` while holding the sync's
   lock (Berkeley DB must not change under tar).
6. Writes `SHA256SUMS-<date>`, copies everything to each destination and checks the sums there.

Files, per destination (`<date>` = YYYYMMDD):

| File | Secret? |
|---|---|
| `carbonian-archive-secret-keys-<date>.asc.gpg` | encrypted |
| `carbonian-archive-revocs-<date>.tar.gpg` | encrypted |
| `carbonian-archive-public-keys-<date>.asc` | public |
| `carbonian-archive-ownertrust-<date>.txt` | public |
| `reprepro-state-<date>.tar.gz` | not secret |
| `SHA256SUMS-<date>` | public |

Keep the passphrase in the password manager, never next to the backup. `--no-secret` makes only
the public part and the reprepro state (safe to run any time, e.g. after a large publish).

Redo the key backup when a key changes (the transition, an extended expiry); the reprepro state
can be refreshed with `--no-secret` as often as wanted.

## The restore drill

```sh
~/src/carbonian/factory/key-restore-drill.sh /mnt/e/carbonian-keys            # asks the passphrase
~/src/carbonian/factory/key-restore-drill.sh /mnt/e/carbonian-keys --no-secret # conf/db and public keys only
```

It works only in a scratch directory (deleted at the end) and only reads the live archive:

1. checks `SHA256SUMS`;
2. imports the public keys, ownertrust and (decrypted through a pipe) the secret keys into a scratch
   `GNUPGHOME`;
3. unpacks `conf/` and `db/` into a scratch reprepro dir (dropping `basedir` from `conf/options`)
   and lists `carbonian-shell` in every suite;
4. `reprepro export`: the indexes are regenerated and signed with the `SignWith` key, and `gpgv`
   verifies each `InRelease` against the backed-up public key. With `--no-secret` the export is
   unsigned and the live `InRelease` files are verified against the backed-up public key instead;
5. compares the regenerated `Packages`/`Sources` with the live ones (a difference only means a sync
   published after the backup).

It ends with `DRILL OK`. Run it after each key backup, and once a year.

Tested on 25/10: the `--no-secret` backup and drill against the real archive (7 suites, 11 indexes
identical to the live ones, every live `InRelease` verifies), and the full secret flow with a
throwaway key in a scratch gpg home (backup, decrypt check, restore, re-sign, verify; a wrong
passphrase fails). The real secret export has not been run by Claude: it waits for the user.

## Restoring for real (a new WSL, or a lost disk)

1. Factory first (H5's `rebuild.sh` when it exists; until then by hand), then:
2. The keys:
   ```sh
   export GNUPGHOME=/srv/build/carbonian/gnupg
   install -d -m700 $GNUPGHOME
   gpg --pinentry-mode loopback --decrypt carbonian-archive-secret-keys-<date>.asc.gpg | gpg --batch --import
   gpg --batch --import-ownertrust carbonian-archive-ownertrust-<date>.txt
   gpg --pinentry-mode loopback --decrypt carbonian-archive-revocs-<date>.tar.gpg | tar -C $GNUPGHOME -xf -
   gpg --fingerprint     # compare with the table above
   ```
   Nothing is passed on the command line: gpg asks the passphrase.
3. reprepro: `mkdir -p /srv/build/carbonian/repo && tar -C /srv/build/carbonian/repo -xzf
   reprepro-state-<date>.tar.gz`, keep the `/srv/build/obsian -> carbonian` link (`conf/options`
   names `basedir /srv/build/obsian/repo`).
4. The pool: copy it back from the NAS (`rsync -a carbonian-nas:carbonian/www/carbonian/pool
   /srv/build/carbonian/repo/`), then `reprepro -b /srv/build/carbonian/repo check` and `checkpool`.
   Anything published after the backup is rebuilt by the sync (its versions are not in the db).
5. `reprepro export`, then `factory/doctor.sh` (the `key` check signs a test message with every
   `SignWith` key).

## Still open (H3)

- The signing-key transition, done on 18/11/2026: the archive signs with the Carbonian key alone. carbonian-release 38
  (`/usr/lib/carbonian/apt-source-migrate`, in its postinst) gave every Carbonian apt source the keyring and removed the
  Obsian key the early ISO had left in /etc/apt/trusted.gpg.d (the Dell had it); apt update clean on the PC, the Dell and the Pi.
  The ISO: rebuilt 04/12 (cdimage.carbonian.org/13/). live-build still writes the one-line source and the loose key (its
  installer stage needs them), and the live system fixes both at every boot (live/config/includes.chroot/usr/lib/live/
  config/1200-carbonian-apt). Left: the Obsian key out of the keyring in a later carbonian-release, once no machine is
  left on an old one.
- The first real export: done by the user on 03/11/2026 (PC Carbonian) to the NAS, `carbonian-nas:carbonian/backup/keys`
  (secret keys, revocation certificates and the Android release key encrypted, public keys, ownertrust, reprepro state;
  SHA256SUMS checked). Still to do: a copy on an offline USB stick.
