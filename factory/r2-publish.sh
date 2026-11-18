#!/bin/sh
# r2-publish.sh: the archive (dists and pool of the reprepro repository) to the R2 bucket served as deb.carbonian.org.
# Run by sync.sh after the NAS copy, or by hand. Credentials: ~/.config/carbonian-r2.env (R2_ACCESS_KEY_ID,
# R2_SECRET_ACCESS_KEY, R2_ENDPOINT); no file, nothing done. Bucket: R2_BUCKET (default carbonian-deb).
#
# The order keeps apt consistent while it runs, since a client can read at any moment:
#   1. the pool, new files only (nothing deleted yet), long cache: a file in the pool never changes;
#   2. dists without InRelease/Release/Release.gpg, then those three: indexes always point to files already there;
#      the dists go up with no-cache, so Cloudflare's edge never serves an index older than the InRelease;
#   3. the pool files nothing points to any more are deleted, and dists files that are gone.
set -eu
ENV=${R2_ENV:-$HOME/.config/carbonian-r2.env}
[ -r "$ENV" ] || { echo "r2-publish: no $ENV, nothing done"; exit 0; }
. "$ENV"
R=${1:-${BUILD_ROOT:-/srv/build}/carbonian/repo}
BUCKET=${R2_BUCKET:-carbonian-deb}
export RCLONE_CONFIG_R2_TYPE=s3 RCLONE_CONFIG_R2_PROVIDER=Cloudflare RCLONE_CONFIG_R2_ACCESS_KEY_ID="$R2_ACCESS_KEY_ID" \
       RCLONE_CONFIG_R2_SECRET_ACCESS_KEY="$R2_SECRET_ACCESS_KEY" RCLONE_CONFIG_R2_ENDPOINT="$R2_ENDPOINT" \
       RCLONE_CONFIG_R2_NO_CHECK_BUCKET=true
o="--fast-list --checksum --transfers 8 --retries 5 --stats 0"
rel='--include /*/InRelease --include /*/Release --include /*/Release.gpg'

rclone copy $o --header-upload "Cache-Control: public, max-age=31536000, immutable" "$R/pool" "r2:$BUCKET/pool"
rclone copy $o --header-upload "Cache-Control: no-cache" --exclude '/*/InRelease' --exclude '/*/Release' \
	--exclude '/*/Release.gpg' "$R/dists" "r2:$BUCKET/dists"
rclone copy $o --header-upload "Cache-Control: no-cache" $rel "$R/dists" "r2:$BUCKET/dists"
rclone sync $o "$R/dists" "r2:$BUCKET/dists"
rclone sync $o "$R/pool" "r2:$BUCKET/pool"
for k in carbonian.asc carbonian.gpg; do
	[ -f "$R/$k" ] && rclone copyto $o --header-upload "Cache-Control: no-cache" "$R/$k" "r2:$BUCKET/$k"
done
echo "r2-publish: $BUCKET up to date"
