# window.sh DIR OUT FROM TO [FPS]: contact sheet of every recorder between two uptimes (each frame
# carries its uptime and the screen's owner, burnt in at capture). Pieces are 2 s: the window is
# rounded out to whole pieces.
D=$1; O=$2; A=$3; B=$4; R=${5:-6}
rm -rf $O; mkdir -p $O/f
F=$(fc-match -f '%{file}' monospace)
for r in $(awk '$2=="run" && $4=="first" {print $3}' $D/loop.log); do
	t0=$(awk -v r=$r '$2=="run" && $3==r && $4=="first" {print $1}' $D/loop.log)
	i=$(awk -v a=$A -v t=$t0 'BEGIN{i=int((a-t)/2); print (i<0?0:i)}')
	j=$(awk -v b=$B -v t=$t0 'BEGIN{print int((b-t)/2)}')
	[ $j -lt 0 ] && continue
	: > $O/$r.txt
	for k in $(seq $i $j); do f=$(printf '%s/%s-%03d.mkv' $D $r $k); [ -f $f ] && echo "file '$f'" >> $O/$r.txt; done
	[ -s $O/$r.txt ] || continue
	case $r in k*) K=$((30 / R)) ;; *) K=$((15 / R)) ;; esac; [ $K -ge 1 ] || K=1
	ffmpeg -v error -f concat -safe 0 -i $O/$r.txt -fps_mode passthrough -vf "select='not(mod(n,$K))',drawtext=fontfile=$F:text=$r:x=8:y=8:fontsize=40:fontcolor=cyan:box=1:boxcolor=black@0.6,scale=480:270" $O/f/$r-%04d.png
done
ls $O/f/*.png 2>/dev/null | awk '{printf "file %c%s%c\nduration 1\n", 39, $0, 39}' > $O/frames.txt
ffmpeg -v error -f concat -safe 0 -i $O/frames.txt -vf "tile=4x4:padding=2" -fps_mode vfr $O/sheet-%02d.png
ls $O/*.png
