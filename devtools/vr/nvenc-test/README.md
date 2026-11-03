# nvenc-test

Encodes 120 synthetic RGBA frames (2400x1080: red, green and blue thirds, a white bar moving along the bottom) with Carbonian's
Monado NVENC module (`comp_phone_nvenc.c`, no ffmpeg) into `out.h264` and prints the time per frame. It needs the NVIDIA driver
(libcuda, libnvidia-encode) and ffnvcodec's headers (`libffmpeg-nvenc-dev`).

    M=~/dev/carbonian/monado/src/xrt/compositor/main
    gcc -O2 -I$M nvenc-test.c $M/comp_phone_nvenc.c -o nvenc-test -ldl && ./nvenc-test
    ffprobe -v error -count_frames -show_entries stream=codec_name,width,height,nb_read_frames -of csv=p=0 out.h264
    ffmpeg -v error -y -i out.h264 -vf 'select=eq(n\,60)' -frames:v 1 frame60.png   # left red, middle green, right blue

Measured 03/11 on the Dell (GTX 1050 Ti, driver 580.196.07): 4.99 ms a frame on average (the copy into NVENC's input buffer
included), 5.74 ms the worst; the stream decodes to 120 frames and the three colours come out right (R, G, B bytes = NVENC's ABGR).
