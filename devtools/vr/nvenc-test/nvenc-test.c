#include "comp_phone_nvenc.h"
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
int main(void) {
	const uint32_t w = 2400, h = 1080;
	char why[160] = "";
	struct phone_nvenc *e = phone_nvenc_create(w, h, 60, 25000000, why, sizeof why);
	if (!e) { printf("create failed: %s\n", why); return 1; }
	uint8_t *img = malloc((size_t)w * h * 4), *au = malloc(4 << 20);
	FILE *f = fopen("out.h264", "wb");
	double total = 0, worst = 0;
	for (int i = 0; i < 120; i++) {
		// left third red, middle green, right blue (bytes R,G,B,A), a white bar moving along the bottom
		for (uint32_t y = 0; y < h; y++)
			for (uint32_t x = 0; x < w; x++) {
				uint8_t *p = img + ((size_t)y * w + x) * 4;
				p[0] = x < w / 3 ? 255 : 0; p[1] = x >= w / 3 && x < 2 * w / 3 ? 255 : 0; p[2] = x >= 2 * w / 3 ? 255 : 0; p[3] = 255;
				if (y > h - 60 && x > (uint32_t)(i * 20) && x < (uint32_t)(i * 20 + 100)) p[0] = p[1] = p[2] = 255;
			}
		struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
		size_t n = phone_nvenc_encode(e, img, i == 0, i, au, 4 << 20);
		clock_gettime(CLOCK_MONOTONIC, &b);
		double ms = (b.tv_sec - a.tv_sec) * 1e3 + (b.tv_nsec - a.tv_nsec) / 1e6;
		if (i > 5) { total += ms; if (ms > worst) worst = ms; }
		if (n == 0) { printf("frame %d: encode failed\n", i); return 1; }
		if (i < 3) printf("frame %d: %zu bytes, %.2f ms\n", i, n, ms);
		fwrite(au, 1, n, f);
	}
	fclose(f);
	printf("120 frames: mean %.2f ms, worst %.2f ms (after the first 6)\n", total / 114, worst);
	phone_nvenc_destroy(e);
	return 0;
}
