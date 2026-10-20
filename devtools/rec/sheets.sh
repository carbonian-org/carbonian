# sheets.sh DIR OUT [FPS] [FIRST_SECONDS]: contact sheets of a boot; every frame carries its uptime
# and the screen's owner (burnt in at capture); runs in the order they started
D=${1:-/var/lib/carbonian-rec/latest}; O=${2:-/tmp/sheets}; R=${3:-3}; T=${4:-15}
rm -rf $O; mkdir -p $O/f
for r in $(awk '$2=="run" && $4=="first" {print $1, $3}' $D/loop.log | sort -n | cut -d' ' -f2); do
	ls $D/$r-*.mkv | sed "s/^/file '/; s/$/'/" > $O/$r.txt
	ffmpeg -v error -f concat -safe 0 -i $O/$r.txt -t $T -vf "fps=$R,drawtext=fontfile=$(fc-match -f '%{file}' monospace):text=$r:x=8:y=8:fontsize=40:fontcolor=cyan:box=1:boxcolor=black@0.6,scale=480:270" $O/f/$r-%04d.png
done
ls $O/f/*.png | awk '{printf "file %c%s%c\nduration 1\n", 39, $0, 39}' > $O/frames.txt
ffmpeg -v error -f concat -safe 0 -i $O/frames.txt -vf "tile=4x4:padding=2" -fps_mode vfr $O/sheet-%02d.png
echo "$(ls $O/f | wc -l) frames"; ls $O/*.png
