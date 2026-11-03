// aoa-test: a phone as a USB accessory (Android Open Accessory), without adb, tethering or a network: handshake, then throughput and latency.
//
//   aoa-test [-v VID:PID] [-s SIZE_KB] [-q IN_FLIGHT] MODE
//   MODES   probe          the AOA protocol version the device speaks (no switch)
//           ping [N]       N small round trips (the phone echoes 'E' packets): the latency, in percentiles
//           tx SECONDS     host to phone: transfers kept in flight, MB/s
//           rx SECONDS     phone to host (the phone writes 64 KB chunks for that long), MB/s
// The first run switches the device into accessory mode (it reappears as 18d1:2d00 or 2d01), so the app (devtools/usb-aoa/android/aoa-test) must be
// installed; the phone asks once whether to let it use the accessory. Needs access to the USB device (sudo, or a udev rule).
// Build: cc -O2 -o aoa-test aoa-test.c $(pkg-config --cflags --libs libusb-1.0)
#define _GNU_SOURCE
#include <libusb-1.0/libusb.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static libusb_context *ctx;
static int verbose;

static double now_s(void) {
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

static int is_accessory(const struct libusb_device_descriptor *d) { return d->idVendor == 0x18d1 && (d->idProduct & 0xfff0) == 0x2d00; }

// the first device that is not a hub and not a host controller, matching VID:PID when given; accessory mode devices first
static int aoa_version(libusb_device_handle *h);
static libusb_device_handle *find(int vid, int pid, int want_accessory) {   // (a vid found by the search stays local)
	libusb_device **list;
	ssize_t n = libusb_get_device_list(ctx, &list);
	libusb_device_handle *h = NULL;
	for (ssize_t i = 0; i < n && h == NULL; i++) {
		struct libusb_device_descriptor d;
		if (libusb_get_device_descriptor(list[i], &d) != 0 || d.bDeviceClass == LIBUSB_CLASS_HUB) continue;
		if (want_accessory ? !is_accessory(&d) : (vid && (d.idVendor != vid || d.idProduct != pid))) continue;
		if (libusb_open(list[i], &h) != 0) { h = NULL; continue; }
		if (!want_accessory && !vid && aoa_version(h) < 1) { libusb_close(h); h = NULL; continue; }   // no device named: the first that speaks AOA
		if (!want_accessory && !vid) { vid = d.idVendor; pid = d.idProduct; }
	}
	libusb_free_device_list(list, 1);
	return h;
}

static int aoa_version(libusb_device_handle *h) {
	uint8_t v[2] = {0};
	int r = libusb_control_transfer(h, 0xC0, 51, 0, 0, v, 2, 1000);
	return r == 2 ? v[0] | (v[1] << 8) : -1;
}

static int switch_to_accessory(libusb_device_handle *h) {
	const char *s[] = {"Carbonian", "Screen", "Carbonian Screen accessory", "1", "https://carbonian.org", "0001"};
	for (int i = 0; i < 6; i++) {
		int r = libusb_control_transfer(h, 0x40, 52, 0, (uint16_t)i, (unsigned char *)s[i], (uint16_t)(strlen(s[i]) + 1), 1000);
		if (r < 0) return r;
	}
	return libusb_control_transfer(h, 0x40, 53, 0, 0, NULL, 0, 1000);
}

static int ep_in, ep_out;
static libusb_device_handle *acc;

static int open_accessory(int vid, int pid) {
	libusb_device_handle *h = find(0, 0, 1);
	if (h == NULL) {
		h = find(vid, pid, 0);
		if (h == NULL) { fprintf(stderr, "aoa-test: no device (sudo? the cable? -v VID:PID)\n"); return -1; }
		int ver = aoa_version(h);
		printf("device %04x:%04x speaks AOA protocol %d\n", vid, pid, ver);
		if (ver < 1) { fprintf(stderr, "aoa-test: no AOA on this device\n"); return -1; }
		int r = switch_to_accessory(h);
		libusb_close(h);
		if (r < 0) { fprintf(stderr, "aoa-test: the switch failed: %s\n", libusb_strerror(r)); return -1; }
		for (int i = 0; i < 50 && (h = find(0, 0, 1)) == NULL; i++) usleep(200000);
		if (h == NULL) { fprintf(stderr, "aoa-test: the device did not come back as an accessory\n"); return -1; }
	}
	libusb_device *dev = libusb_get_device(h);
	struct libusb_config_descriptor *cfg;
	if (libusb_get_active_config_descriptor(dev, &cfg) != 0) return -1;
	int ifn = -1;
	for (int i = 0; i < cfg->bNumInterfaces && ifn < 0; i++) {
		const struct libusb_interface_descriptor *id = &cfg->interface[i].altsetting[0];
		int in = 0, out = 0;
		for (int e = 0; e < id->bNumEndpoints; e++) {
			const struct libusb_endpoint_descriptor *ed = &id->endpoint[e];
			if ((ed->bmAttributes & 3) != LIBUSB_TRANSFER_TYPE_BULK) continue;
			if (ed->bEndpointAddress & 0x80) in = ed->bEndpointAddress; else out = ed->bEndpointAddress;
		}
		if (in && out && id->bInterfaceClass == 0xff && id->bInterfaceSubClass != 0x42) { ifn = i; ep_in = in; ep_out = out; }
		else if (in && out && ifn < 0 && id->bInterfaceSubClass != 0x42) { ifn = i; ep_in = in; ep_out = out; }
	}
	libusb_free_config_descriptor(cfg);
	if (ifn < 0) { fprintf(stderr, "aoa-test: no bulk interface\n"); return -1; }
	libusb_set_auto_detach_kernel_driver(h, 1);
	int r = libusb_claim_interface(h, ifn);
	if (r != 0) { fprintf(stderr, "aoa-test: claim: %s\n", libusb_strerror(r)); return -1; }
	struct libusb_device_descriptor d;
	libusb_get_device_descriptor(dev, &d);
	const char *sp[] = {"?", "1.5M", "12M", "480M", "5000M", "10000M"};
	int sped = libusb_get_device_speed(dev);
	printf("accessory %04x:%04x, link %s, endpoints in 0x%02x out 0x%02x\n", d.idVendor, d.idProduct, sped >= 0 && sped < 6 ? sp[sped] : "?", ep_in, ep_out);
	acc = h;
	return 0;
}

// ---- N transfers kept in flight in one direction ----
struct pump {
	struct libusb_transfer **t;
	int n, size;
	unsigned char endpoint;
	uint64_t bytes, last_bytes;
	int stop, dead;
};

static void LIBUSB_CALL done(struct libusb_transfer *t) {
	struct pump *p = t->user_data;
	if (t->status == LIBUSB_TRANSFER_COMPLETED || (t->status == LIBUSB_TRANSFER_TIMED_OUT && t->actual_length > 0)) {
		p->bytes += (uint64_t)t->actual_length;
		if (!p->stop) {
			t->length = p->size;
			if (libusb_submit_transfer(t) != 0) p->dead++;
			return;
		}
	} else if (t->status == LIBUSB_TRANSFER_TIMED_OUT) {
		if (!p->stop && libusb_submit_transfer(t) == 0) return;   // an idle IN endpoint: ask again
	} else if (!p->stop) {
		fprintf(stderr, "aoa-test: transfer status %d\n", t->status);
	}
	p->dead++;
}

static void run_pump(unsigned char ep, int size, int inflight, double secs, const char *what) {
	struct pump p = {.n = inflight, .size = size, .endpoint = ep};
	p.t = calloc((size_t)inflight, sizeof *p.t);
	for (int i = 0; i < inflight; i++) {
		unsigned char *buf = calloc(1, (size_t)size);
		p.t[i] = libusb_alloc_transfer(0);
		libusb_fill_bulk_transfer(p.t[i], acc, ep, buf, size, done, &p, 2000);
		if (libusb_submit_transfer(p.t[i]) != 0) { fprintf(stderr, "aoa-test: submit failed\n"); return; }
	}
	double t0 = now_s(), last = t0;
	while (now_s() - t0 < secs && p.dead < inflight) {
		struct timeval tv = {0, 100000};
		libusb_handle_events_timeout(ctx, &tv);
		double now = now_s();
		if (now - last >= 1.0) {
			if (verbose || 1) printf("  %s %.1f MB/s\n", what, (double)(p.bytes - p.last_bytes) / (now - last) / 1e6);
			p.last_bytes = p.bytes;
			last = now;
		}
	}
	double dt = now_s() - t0;
	p.stop = 1;
	for (int i = 0; i < inflight; i++) libusb_cancel_transfer(p.t[i]);
	for (int i = 0; i < 20 && p.dead < inflight; i++) { struct timeval tv = {0, 50000}; libusb_handle_events_timeout(ctx, &tv); }
	printf("%s: %.1f MB/s (%.0f Mbit/s) over %.1f s, %d KB transfers x %d in flight\n", what, (double)p.bytes / dt / 1e6, (double)p.bytes * 8 / dt / 1e6, dt, size / 1024, inflight);
}

static int cmp(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }

static void ping(int n) {
	unsigned char out[64] = {'E'}, in[64];
	double *rtt = calloc((size_t)n, sizeof *rtt);
	int got = 0, lost = 0;
	for (int i = 0; i < n; i++) {
		memcpy(out + 1, &i, 4);
		int sent, recv;
		double t = now_s();
		if (libusb_bulk_transfer(acc, ep_out, out, 64, &sent, 1000) != 0) { lost++; continue; }
		if (libusb_bulk_transfer(acc, ep_in, in, 64, &recv, 1000) != 0) { lost++; continue; }
		rtt[got++] = (now_s() - t) * 1000;
		usleep(2000);
	}
	if (got == 0) { printf("ping: no answers (is the app open on the phone?)\n"); return; }
	qsort(rtt, (size_t)got, sizeof *rtt, cmp);
	printf("ping: %d answers, %d lost; round trip ms: min %.2f  p50 %.2f  p90 %.2f  p99 %.2f  max %.2f\n", got, lost, rtt[0], rtt[got / 2], rtt[got * 9 / 10],
	       rtt[got * 99 / 100 >= got ? got - 1 : got * 99 / 100], rtt[got - 1]);
}

int main(int argc, char **argv) {
	int vid = 0, pid = 0, size_kb = 256, inflight = 8, opt;
	while ((opt = getopt(argc, argv, "v:s:q:V")) != -1) {
		if (opt == 'v') sscanf(optarg, "%x:%x", &vid, &pid);
		else if (opt == 's') size_kb = atoi(optarg);
		else if (opt == 'q') inflight = atoi(optarg);
		else if (opt == 'V') verbose = 1;
		else return 2;
	}
	if (optind >= argc) { fprintf(stderr, "usage: aoa-test [-v VID:PID] [-s SIZE_KB] [-q IN_FLIGHT] probe|ping [N]|tx SECONDS|rx SECONDS\n"); return 2; }
	const char *mode = argv[optind];
	if (libusb_init(&ctx) != 0) return 1;
	if (strcmp(mode, "probe") == 0) {
		libusb_device_handle *h = find(vid, pid, 0);
		if (h == NULL) { fprintf(stderr, "aoa-test: no device (sudo?)\n"); return 1; }
		printf("AOA protocol version: %d\n", aoa_version(h));
		return 0;
	}
	if (open_accessory(vid, pid) != 0) return 1;
	double arg = optind + 1 < argc ? atof(argv[optind + 1]) : 0;
	if (strcmp(mode, "ping") == 0) { sleep(1); ping(arg > 0 ? (int)arg : 500); }
	else if (strcmp(mode, "tx") == 0) run_pump((unsigned char)ep_out, size_kb * 1024, inflight, arg > 0 ? arg : 5, "host to phone");
	else if (strcmp(mode, "rx") == 0) {
		unsigned char cmd[5] = {'T', 0, 0, 0, (unsigned char)(arg > 0 ? arg : 5)};
		int sent;
		libusb_bulk_transfer(acc, ep_out, cmd, 5, &sent, 1000);
		run_pump((unsigned char)ep_in, size_kb * 1024, inflight, arg > 0 ? arg : 5, "phone to host");
	} else { fprintf(stderr, "aoa-test: unknown mode %s\n", mode); return 2; }
	libusb_release_interface(acc, 0);
	libusb_close(acc);
	libusb_exit(ctx);
	return 0;
}
