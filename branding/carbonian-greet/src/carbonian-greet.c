// carbonian-greet: the Carbonian console login, a greeter for greetd(1).
//
// It only draws and reads keys; greetd does the authentication (PAM), the session and the
// privilege drop, talking to us over the IPC socket in $GREETD_SOCK (greetd-ipc(7)).
//
// Screen: the fastfetch banner rendered by carbonian-console-fetch (/run/carbonian/console-banner,
// already centred) with "login" and "password" fields at the spot it saved in
// /run/carbonian/console-prompt. Everything is redrawn in place: no scrolling, no flicker.
// The banner fades in from the background colour and the screen fades out on success, by
// animating the 16-colour console palette (PIO_CMAP). fbcon does not recolour text that is
// already on screen, so every fade step repaints the screen over itself (no clear).
//
// While greetd checks the password (the PAM hash takes ~1.3 s on a Pi 2) the purple of the
// logo pulses and "checking" gets moving dots. The verdict is stamped under the fields,
// film style but in the house colours: letter-spaced ACCESS DENIED (soft red) or ACCESS GRANTED
// (Carbonian lilac) between grey dots, typed in and blinking.
//
// After a session ends (logout), the screen the user left dissolves into the background
// ("carbonian-splash dissolve") and the banner is printed back in line by line, like a terminal
// writing it. The first start after boot fades the palette in instead (the boot animation
// just ran); /run/carbonian-greet/seen tells the two apart.
//
// Keys: Enter submits, Backspace and Ctrl-U edit, Esc in the password field goes back to the
// login name, Ctrl-C clears the field.
#include <errno.h>
#include <math.h>
#include <fcntl.h>
#include <linux/kd.h>
#include <poll.h>
#include <pwd.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#define BANNER "/run/carbonian/console-banner"
#define PROMPT "/run/carbonian/console-prompt"
#define FIELD_MAX 256
#define SEEN "/run/carbonian-greet/seen"
#define SPLASH "/usr/lib/carbonian/carbonian-splash"
#define CARBONIAN_SESSION "/usr/bin/carbonian-session"
#define FADE_STEPS 12
#define FADE_FRAME_MS 25

static int sock = -1;
static int row, col;            // top-left of the login fields
static time_t banner_mtime;
static char banner[16384];
static size_t banner_len;
static struct termios saved_tio;
static unsigned char pal_orig[48];
static int have_pal;

// ---------- terminal ----------

static void out(const char *fmt, ...) {
  char buf[4096];
  va_list ap;
  va_start(ap, fmt);
  int n = vsnprintf(buf, sizeof buf, fmt, ap);
  va_end(ap);
  if (n > (int)sizeof buf - 1) n = sizeof buf - 1;
  for (int off = 0; off < n;) {
    ssize_t w = write(STDOUT_FILENO, buf + off, n - off);
    if (w <= 0) { if (errno == EINTR) continue; return; }
    off += w;
  }
}

static void sleep_ms(long ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  nanosleep(&t, NULL);
}

static void tty_raw(void) {
  struct termios t;
  if (tcgetattr(STDIN_FILENO, &saved_tio)) return;
  t = saved_tio;
  t.c_lflag &= ~(ICANON | ECHO | ISIG | IEXTEN);
  t.c_iflag &= ~(IXON | ICRNL);
  t.c_oflag |= OPOST | ONLCR;   // greetd hands the VT over without newline translation
  t.c_cc[VMIN] = 1;
  t.c_cc[VTIME] = 0;
  tcsetattr(STDIN_FILENO, TCSANOW, &t);
}

static void tty_restore(void) { tcsetattr(STDIN_FILENO, TCSANOW, &saved_tio); }

// palette: fade between the background colour (entry 0) and the real palette
static void pal_set(double k) { // k = 1: real palette, 0: everything background
  if (!have_pal) return;
  unsigned char p[48];
  for (int i = 0; i < 48; i++) {
    int bg = pal_orig[i % 3];
    p[i] = (unsigned char)(bg + (pal_orig[i] - bg) * k);
  }
  ioctl(STDOUT_FILENO, PIO_CMAP, p);
}

static void repaint(void);

static void fade(double from, double to) {
  for (int s = 1; s <= FADE_STEPS; s++) {
    pal_set(from + (to - from) * s / FADE_STEPS);
    repaint();
    sleep_ms(FADE_FRAME_MS);
  }
}

// scale only magenta and bright magenta (5, 13) between the background and their real colour
static void pal_pulse(double k) {
  if (!have_pal) return;
  unsigned char p[48];
  memcpy(p, pal_orig, sizeof p);
  for (int e = 5; e <= 13; e += 8)
    for (int c = 0; c < 3; c++) {
      int bg = pal_orig[c];
      p[e * 3 + c] = (unsigned char)(bg + (pal_orig[e * 3 + c] - bg) * k);
    }
  ioctl(STDOUT_FILENO, PIO_CMAP, p);
}

// never leave the console palette faded out if greetd stops us mid-animation
static void on_term(int sig) {
  (void)sig;
  if (have_pal) ioctl(STDOUT_FILENO, PIO_CMAP, pal_orig);
  tcsetattr(STDIN_FILENO, TCSANOW, &saved_tio);
  _exit(1);
}

// ---------- screen ----------

static void write_all_out(const char *p, size_t n) {
  while (n) {
    ssize_t w = write(STDOUT_FILENO, p, n);
    if (w <= 0) { if (errno == EINTR) continue; return; }
    p += w; n -= w;
  }
}

static void load_layout(void) {
  struct winsize ws = {0};
  ioctl(STDOUT_FILENO, TIOCGWINSZ, &ws);
  FILE *f = fopen(PROMPT, "r");
  if (!f || fscanf(f, "%d %d", &row, &col) != 2 || row < 1 || col < 1 ||
      (ws.ws_row && row + 3 > ws.ws_row) || (ws.ws_col && col + 30 > ws.ws_col)) {
    row = ws.ws_row ? ws.ws_row / 2 : 12;
    col = ws.ws_col > 30 ? ws.ws_col / 2 - 12 : 1;
  }
  if (f) fclose(f);
}

static void draw_banner(void) {
  out("\033[H\033[2J\033[?25l");
  struct stat st;
  banner_mtime = stat(BANNER, &st) == 0 ? st.st_mtime : 0;
  banner_len = 0;
  int fd = open(BANNER, O_RDONLY);
  if (fd >= 0) {
    ssize_t n;
    while (banner_len < sizeof banner && (n = read(fd, banner + banner_len, sizeof banner - banner_len)) > 0)
      banner_len += n;
    close(fd);
  }
  write_all_out(banner, banner_len);
  load_layout();
}

// print the banner one line at a time (the logo top-down, then the info column)
static void scan_banner(void) {
  struct stat st;
  banner_mtime = stat(BANNER, &st) == 0 ? st.st_mtime : 0;
  banner_len = 0;
  int fd = open(BANNER, O_RDONLY);
  if (fd >= 0) {
    ssize_t n;
    while (banner_len < sizeof banner && (n = read(fd, banner + banner_len, sizeof banner - banner_len)) > 0)
      banner_len += n;
    close(fd);
  }
  load_layout();
  out("\033[H\033[2J\033[?25l");
  size_t start = 0;
  for (size_t i = 0; i < banner_len; i++)
    if (banner[i] == '\n') {
      write_all_out(banner + start, i + 1 - start);
      start = i + 1;
      sleep_ms(22);
    }
  write_all_out(banner + start, banner_len - start);
}

static int banner_changed(void) {
  struct stat st;
  return stat(BANNER, &st) == 0 && st.st_mtime != banner_mtime;
}

enum field { F_USER, F_PASS };

static struct { enum field active; char user[256]; size_t passlen; const char *msg; int err; } ui;

static void draw_fields(enum field active, const char *user, size_t passlen, const char *msg, int msg_err) {
  ui.active = active; snprintf(ui.user, sizeof ui.user, "%s", user); ui.passlen = passlen; ui.msg = msg; ui.err = msg_err;
  out("\033[%d;%dH\033[J", row, col);
  out("\033[1;35m%s\033[0m \033[90mlogin\033[0m     \033[97m%s\033[0m", active == F_USER ? "»" : " ", user);
  if (active == F_PASS) {
    out("\033[%d;%dH\033[1;35m»\033[0m \033[90mpassword\033[0m  \033[35m", row + 1, col);
    for (size_t i = 0; i < passlen && i < 40; i++) out("·");
    out("\033[0m");
  }
  if (msg && *msg) {
    static const char *style[] = {"\033[90m", "\033[1;31m", "\033[90m·  \033[1;31m", "\033[90m·  \033[1;95m"};
    int st = msg_err >= 0 && msg_err <= 3 ? msg_err : 1;
    out("\033[%d;%dH  %s%s%s\033[0m", row + 3, col, style[st], msg, st >= 2 ? "\033[90m  ·" : "");
  }
  // cursor at the end of the active field
  if (active == F_USER)
    out("\033[%d;%dH\033[?25h", row, col + 12 + (int)strlen(user));
  else
    out("\033[%d;%dH\033[?25h", row + 1, col + 12 + (int)(passlen < 40 ? passlen : 40));
}

// paint the banner and the fields over what is on screen (cursor home, no clear)
static void repaint(void) {
  out("[?25l[H");
  write_all_out(banner, banner_len);
  char user[sizeof ui.user];
  memcpy(user, ui.user, sizeof user);   // draw_fields() rewrites ui
  draw_fields(ui.active, user, ui.passlen, ui.msg, ui.err);
}

enum { MSG_INFO, MSG_ERROR, MSG_DENIED, MSG_GRANTED };

// type the verdict in letter by letter, then blink it twice; it stays in ui.msg afterwards
static void stamp(const char *word, int kind) {
  static char text[64], partial[64];
  size_t n = 0;                       // "ACCESS DENIED" -> "A C C E S S   D E N I E D"
  for (const char *c = word; *c && n + 3 < sizeof text; c++) {
    if (c != word) text[n++] = ' ';
    text[n++] = *c == ' ' ? ' ' : *c;
  }
  text[n] = 0;
  for (size_t i = 1; i <= n && i < sizeof partial; i++) {
    if (text[i - 1] == ' ') continue;  // type letters, not the gaps
    memcpy(partial, text, i);
    partial[i] = 0;
    ui.msg = partial;
    ui.err = kind;
    repaint();
    out("\033[?25l");                // no cursor while the verdict is on stage
    sleep_ms(28);
  }
  ui.msg = text;
  for (int b = 0; b < 2; b++) {
    out("\033[%d;%dH\033[K", row + 3, col);
    sleep_ms(110);
    repaint();
    out("\033[?25l");
    sleep_ms(140);
  }
}

// ---------- input ----------

enum key_result { K_ENTER, K_BACK, K_EOF };

// Edit buf in place; redraws through the callback. Returns on Enter, Esc or EOF.
static enum key_result read_field(char *buf, enum field which, const char *user,
                                  const char **msg, int *msg_err) {
  size_t len = strlen(buf);
  for (;;) {
    draw_fields(which, which == F_USER ? buf : user, which == F_PASS ? len : 0, *msg, *msg_err);
    struct pollfd p = {STDIN_FILENO, POLLIN, 0};
    int r = poll(&p, 1, 1000);
    if (r == 0) {
      if (which == F_USER && banner_changed()) { draw_banner(); } // e.g. the IP showed up
      continue;
    }
    if (r < 0) { if (errno == EINTR) continue; return K_EOF; }
    unsigned char c;
    if (read(STDIN_FILENO, &c, 1) != 1) return K_EOF;
    if (*msg && c != '\r' && c != '\n') { *msg = NULL; } // typing clears the last message
    if (c == '\r' || c == '\n') return K_ENTER;
    if (c == 4 && len == 0) return K_EOF;                 // Ctrl-D on an empty field
    if (c == 0x1b) {                                      // Esc, or the start of a key sequence
      struct pollfd q = {STDIN_FILENO, POLLIN, 0};
      if (poll(&q, 1, 30) > 0) {                          // swallow arrows, F-keys...
        unsigned char junk[16];
        read(STDIN_FILENO, junk, sizeof junk);
        continue;
      }
      if (which == F_PASS) return K_BACK;
      continue;
    }
    if (c == 0x7f || c == 0x08) { if (len) buf[--len] = 0; continue; }
    if (c == 0x15 || c == 0x03) { len = 0; buf[0] = 0; continue; }  // Ctrl-U, Ctrl-C
    if (c >= 0x20 && c < 0x7f && len < FIELD_MAX - 1) { buf[len++] = (char)c; buf[len] = 0; }
  }
}

// ---------- greetd IPC ----------

static int ipc_connect(void) {
  const char *path = getenv("GREETD_SOCK");
  if (!path) return -1;
  int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
  struct sockaddr_un a = {.sun_family = AF_UNIX};
  strncpy(a.sun_path, path, sizeof a.sun_path - 1);
  if (fd < 0 || connect(fd, (struct sockaddr *)&a, sizeof a)) return -1;
  return fd;
}

static int write_all(int fd, const void *p, size_t n) {
  const char *c = p;
  while (n) {
    ssize_t w = write(fd, c, n);
    if (w <= 0) { if (errno == EINTR) continue; return -1; }
    c += w; n -= w;
  }
  return 0;
}

static int read_all(int fd, void *p, size_t n) {
  char *c = p;
  while (n) {
    ssize_t r = read(fd, c, n);
    if (r <= 0) { if (r < 0 && errno == EINTR) continue; return -1; }
    c += r; n -= r;
  }
  return 0;
}

// append s as a JSON string literal
static void json_str(char *dst, size_t cap, const char *s) {
  size_t n = strlen(dst);
  if (n + 2 >= cap) return;
  dst[n++] = '"';
  for (; *s && n + 7 < cap; s++) {
    unsigned char c = (unsigned char)*s;
    if (c == '"' || c == '\\') { dst[n++] = '\\'; dst[n++] = (char)c; }
    else if (c < 0x20) n += snprintf(dst + n, cap - n, "\\u%04x", c);
    else dst[n++] = (char)c;
  }
  dst[n++] = '"';
  dst[n] = 0;
}

static int ipc_send(const char *json) {
  uint32_t len = (uint32_t)strlen(json);
  return write_all(sock, &len, 4) || write_all(sock, json, len) ? -1 : 0;
}

static char *ipc_recv(void) {
  uint32_t len;
  if (read_all(sock, &len, 4) || len > 65536) return NULL;
  char *b = malloc(len + 1);
  if (!b || read_all(sock, b, len)) { free(b); return NULL; }
  b[len] = 0;
  return b;
}

// value of a string field in a flat JSON object (enough for greetd's replies)
static void json_get(const char *js, const char *key, char *dst, size_t cap) {
  char pat[64];
  snprintf(pat, sizeof pat, "\"%s\"", key);
  dst[0] = 0;
  const char *p = strstr(js, pat);
  if (!p) return;
  p += strlen(pat);
  while (*p == ' ' || *p == ':') p++;
  if (*p != '"') return;
  p++;
  size_t n = 0;
  while (*p && *p != '"' && n + 1 < cap) {
    if (*p == '\\' && p[1]) {
      p++;
      char c = *p == 'n' ? ' ' : *p == 't' ? ' ' : *p == 'u' ? '?' : *p;
      if (*p == 'u') p += 4 < strlen(p) ? 4 : 0;
      dst[n++] = c;
      p++;
    } else dst[n++] = *p++;
  }
  dst[n] = 0;
}

static char *request(const char *json) { return ipc_send(json) ? NULL : ipc_recv(); }

// like request(), animating the screen until greetd answers
static char *request_animated(const char *json) {
  if (ipc_send(json)) return NULL;
  static const char *dots[] = {"checking", "checking.", "checking..", "checking..."};
  for (int frame = 0;; frame++) {
    struct pollfd p = {sock, POLLIN, 0};
    int r = poll(&p, 1, 60);
    if (r != 0) break;                                    // answer (or error) is in
    pal_pulse(0.6 + 0.4 * cos(frame * 0.35));
    ui.msg = dots[(frame / 5) % 4];
    repaint();
  }
  pal_pulse(1);
  return ipc_recv();
}

static void cancel(void) { free(request("{\"type\":\"cancel_session\"}")); }

// ---------- main flow ----------

static void finish_and_exit(void) {
  fade(1, 0);
  out("\033[H\033[2J\033[?25h");
  pal_set(1);
  tty_restore();
  exit(0);
}

int main(void) {
  sock = ipc_connect();
  if (sock < 0) { fprintf(stderr, "carbonian-greet: no greetd socket ($GREETD_SOCK)\n"); return 1; }
  have_pal = ioctl(STDOUT_FILENO, GIO_CMAP, pal_orig) == 0;
  signal(SIGTERM, on_term);
  signal(SIGHUP, on_term);
  signal(SIGINT, on_term);
  tty_raw();
  out("\033[?25l");
  if (access(SEEN, F_OK) == 0) {             // back from a session: dissolve it, print the banner
    pid_t pid = fork();
    if (pid == 0) { execl(SPLASH, SPLASH, "dissolve", (char *)NULL); _exit(127); }
    if (pid > 0) waitpid(pid, NULL, 0);
    scan_banner();
    draw_fields(F_USER, "", 0, NULL, 0);
  } else {                                   // first start after boot: palette fade-in
    int f = open(SEEN, O_CREAT | O_WRONLY | O_CLOEXEC, 0644);
    if (f >= 0) close(f);
    pal_set(0);
    draw_banner();
    draw_fields(F_USER, "", 0, NULL, 0);
    fade(0, 1);
  }

  char user[FIELD_MAX] = "", pass[FIELD_MAX] = "", kind[64];
  const char *msg = NULL;
  int msg_err = 0;
  static char msgbuf[512];

  for (;;) {
    // 1. login name
    if (read_field(user, F_USER, NULL, &msg, &msg_err) == K_EOF) { user[0] = 0; continue; }
    if (!user[0]) continue;

    // 2. greetd conversation
    char js[1024] = "{\"type\":\"create_session\",\"username\":";
    json_str(js, sizeof js, user);
    strcat(js, "}");
    char *r = request(js);
    for (;;) {
      if (!r) { msg = "greetd went away"; msg_err = 1; break; }
      json_get(r, "type", kind, sizeof kind);
      if (!strcmp(kind, "success")) {
        // the Carbonian session (carbonian-shell + foot) when installed, else the login shell
        char st[1024] = "{\"type\":\"start_session\",\"cmd\":[";
        if (access(CARBONIAN_SESSION, X_OK) == 0) {
          json_str(st, sizeof st, CARBONIAN_SESSION);
          strcat(st, "],\"env\":[\"TERM=linux\"]}");
        } else {
          struct passwd *pw = getpwnam(user);
          const char *sh = pw && pw->pw_shell && *pw->pw_shell ? pw->pw_shell : "/bin/sh";
          json_str(st, sizeof st, sh);
          strcat(st, ",\"-l\"],\"env\":[\"TERM=linux\"]}");
        }
        free(r);
        r = request(st);
        json_get(r ? r : "", "type", kind, sizeof kind);
        if (r && !strcmp(kind, "success")) {
          free(r);
          stamp("ACCESS GRANTED", MSG_GRANTED);
          sleep_ms(500);
          finish_and_exit();
        }
        json_get(r ? r : "", "description", msgbuf, sizeof msgbuf);
        msg = *msgbuf ? msgbuf : "could not start the session"; msg_err = 1;
        cancel();
        break;
      }
      if (!strcmp(kind, "error")) {
        char et[64];
        json_get(r, "error_type", et, sizeof et);
        json_get(r, "description", msgbuf, sizeof msgbuf);
        free(r);
        cancel();
        if (!strcmp(et, "auth_error")) {      // wrong password: ask again for the same user
          stamp("ACCESS DENIED", MSG_DENIED);
          msg = ui.msg; msg_err = MSG_DENIED;
          char again[1024] = "{\"type\":\"create_session\",\"username\":";
          json_str(again, sizeof again, user);
          strcat(again, "}");
          r = request(again);
          continue;
        }
        msg = *msgbuf ? msgbuf : "login failed"; msg_err = 1;
        r = NULL;
        break;
      }
      if (!strcmp(kind, "auth_message")) {
        char at[32];
        json_get(r, "auth_message_type", at, sizeof at);
        json_get(r, "auth_message", msgbuf, sizeof msgbuf);
        free(r);
        if (!strcmp(at, "secret") || !strcmp(at, "visible")) {
          pass[0] = 0;
          enum key_result k = read_field(pass, F_PASS, user, &msg, &msg_err);
          if (k != K_ENTER) {                 // Esc / Ctrl-D: back to the login name
            explicit_bzero(pass, sizeof pass);
            cancel();
            r = NULL;
            msg = NULL;
            break;
          }
          draw_fields(F_PASS, user, strlen(pass), "checking", 0);
          char resp[FIELD_MAX * 6 + 64] = "{\"type\":\"post_auth_message_response\",\"response\":";
          json_str(resp, sizeof resp, pass);
          strcat(resp, "}");
          explicit_bzero(pass, sizeof pass);
          r = request_animated(resp);
          explicit_bzero(resp, sizeof resp);
          continue;
        }
        // info / error from PAM: show it and acknowledge
        msg = msgbuf; msg_err = !strcmp(at, "error");
        r = request("{\"type\":\"post_auth_message_response\",\"response\":null}");
        continue;
      }
      free(r);
      cancel();
      msg = "unexpected reply from greetd"; msg_err = 1;
      break;
    }
  }
}
